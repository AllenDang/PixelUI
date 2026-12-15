"""Try a local model with the full GBNF and task, without library source access.

Output is not repaired or completed by a template expander. Optional constrained
decoding uses the same file the model reads. Run reference validation, isolated
Cargo and task-specific behavioral checks separately.
"""

import argparse
import hashlib
import json
import sys
from pathlib import Path
from urllib.request import ProxyHandler, Request, build_opener


def serve_trial(args, grammar, messages):
    request = {
        "messages": messages,
        "temperature": 0, "seed": 0, "max_tokens": args.max_new_tokens, "cache_prompt": False,
    }
    if args.constrain:
        request["grammar"] = grammar.decode("utf-8")
    opener = build_opener(ProxyHandler({}))
    with opener.open(Request(
        f"http://127.0.0.1:{args.server_port}/v1/chat/completions",
        data=json.dumps(request, ensure_ascii=False).encode("utf-8"),
        headers={"Content-Type": "application/json"},
    ), timeout=300) as response:
        result = json.load(response)
    choice, = result["choices"]
    print(choice["message"]["content"], end="")
    print(json.dumps({"grammar": hashlib.sha256(grammar).hexdigest(), "constrained": args.constrain,
                      "finish": choice["finish_reason"], "usage": result["usage"], "model": result["model"]}), file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("grammar", type=Path)
    parser.add_argument("task", type=Path, help="plain-language task, without API hints")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--model", type=Path, help="already-local Transformers model directory")
    mode.add_argument("--server-port", type=int, help="llama-server on loopback; do not enable tools or context truncation")
    parser.add_argument("--constrain", action="store_true", help="also send the GBNF as a decoder constraint (llama-server)")
    parser.add_argument("--device", choices=("cpu", "mps", "cuda"), default="cpu")
    parser.add_argument("--max-new-tokens", type=int, default=768)
    args = parser.parse_args()
    grammar = args.grammar.read_bytes()
    task = args.task.read_text(encoding="utf-8").strip()
    messages = [{"role": "system", "content": grammar.decode("utf-8")},
                {"role": "user", "content": task + "\n\nReturn only the Rust source."}]
    if args.server_port:
        serve_trial(args, grammar, messages)
        return
    if args.constrain:
        parser.error("--constrain requires --server-port")

    import torch
    from transformers import AutoModelForCausalLM, AutoTokenizer, DynamicCache

    model_dir = args.model.resolve(strict=True)
    tokenizer = AutoTokenizer.from_pretrained(model_dir, local_files_only=True)
    if tokenizer.chat_template:
        prompt = tokenizer.apply_chat_template(messages, tokenize=False, add_generation_prompt=True)
    else:
        prompt = messages[0]["content"] + "\nTask:\n" + messages[1]["content"] + "\n\nRust source:\n"
    tokens = tokenizer(prompt, add_special_tokens=False, return_tensors="pt").input_ids.to(args.device)
    model = AutoModelForCausalLM.from_pretrained(
        model_dir, local_files_only=True, dtype=torch.float32 if args.device == "cpu" else torch.float16,
        attn_implementation="sdpa",
    ).to(args.device).eval()
    length = tokens.shape[1]
    if length + args.max_new_tokens > model.config.max_position_embeddings:
        raise SystemExit("full grammar and output cannot fit; refusing to truncate the API reference")
    print(f"grammar={hashlib.sha256(grammar).hexdigest()} tokens={len(tokenizer.encode(grammar.decode('utf-8'), add_special_tokens=False))}; prompt={length} tokens", file=sys.stderr, flush=True)

    cache = DynamicCache(config=model.config)
    eos = model.generation_config.eos_token_id
    eos = eos if isinstance(eos, list) else [eos]
    out = []
    finish = "token budget"
    with torch.inference_mode():
        # Bound peak attention memory without dropping any of the reference.
        for chunk in tokens[:, :-1].split(512, dim=1):
            model(chunk, past_key_values=cache, use_cache=True, logits_to_keep=1)
        token = tokens[:, -1:]
        for _ in range(args.max_new_tokens):
            logits = model(token, past_key_values=cache, use_cache=True, logits_to_keep=1).logits
            token = logits.argmax(dim=-1)
            item = token.item()
            if item in eos:
                finish = "end token"
                break
            out.append(item)
    print(tokenizer.decode(out, skip_special_tokens=False), end="")
    print(f"generated={len(out)} tokens; stop={finish}", file=sys.stderr)


if __name__ == "__main__":
    main()
