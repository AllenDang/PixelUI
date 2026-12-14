"""Run an optional grammar-only cold-start trial with a local causal language model.

The model scores alternative GBNF productions against the task. The constrained
expander supplies the fixed Rust terminals and inserts task data as Rust literals.
Neither this probe nor its Python/model dependencies are used by PixelUI or CI.
"""

import argparse
import copy
import json
import os
import sys
from pathlib import Path

from emit_pixelui_app import expand, productions


class LocalChoices:
    def __init__(self, model_path, grammar, device):
        os.environ["HF_HUB_OFFLINE"] = "1"
        os.environ["TRANSFORMERS_OFFLINE"] = "1"
        import torch
        from transformers import AutoModelForCausalLM, AutoTokenizer

        torch.set_num_threads(4)
        self.torch = torch
        self.device = device
        self.model = AutoModelForCausalLM.from_pretrained(
            model_path, local_files_only=True, dtype=torch.float32,
        ).to(device).eval()
        self.tokenizer = AutoTokenizer.from_pretrained(model_path, local_files_only=True)
        self.rules = productions(grammar)
        self.trace = []

    def pick(self, rule, task):
        torch = self.torch
        alternatives = [branch[0] for branch in self.rules[rule]]
        if not all(len(branch) == 1 for branch in self.rules[rule]):
            raise ValueError(f"expected named alternatives for {rule}")
        # Present only the current rule's shortlist; all alternatives are
        # parsed from the supplied file, not from the repository or an example.
        prefix = f"GBNF: {rule} ::= {' | '.join(alternatives)}\n# {task}\n# Selected production:"
        ids = self.tokenizer(prefix, return_tensors="pt", add_special_tokens=False).input_ids.to(self.device)
        scores = []
        with torch.inference_mode():
            context = self.model(ids, use_cache=True, logits_to_keep=1)
            first = context.logits[0, -1].log_softmax(dim=-1)
            for candidate in alternatives:
                suffix = self.tokenizer(" " + candidate, return_tensors="pt", add_special_tokens=False).input_ids.to(self.device)
                score = first[suffix[0, 0]].item()
                if suffix.shape[1] > 1:
                    logits = self.model(
                        suffix[:, :-1], past_key_values=copy.deepcopy(context.past_key_values),
                        use_cache=True,
                    ).logits[0].log_softmax(dim=-1)
                    score += logits.gather(1, suffix[:, 1:].T).sum().item()
                scores.append(round(score / suffix.shape[1], 5))
        selected = alternatives[max(range(len(scores)), key=scores.__getitem__)]
        self.trace.append({"rule": rule, "selected": selected, "scores": dict(zip(alternatives, scores, strict=True))})
        return selected


def plan_for(model, task):
    def string(text):
        return json.dumps(text, ensure_ascii=False)

    request = task["request"]
    root = model.pick("root", request)
    choose = {"root": [root]}
    fill = {}
    repeat = {}
    title = string(task["title"])
    if root == "catalog-app":
        entry_kind = model.pick("catalog-entries", request)
        choose["catalog-entries"] = [entry_kind]
        if entry_kind == "selected-panels":
            panels = task["panels"]
            choose["panel-entry"] = [model.pick("panel-entry", panel["request"]) for panel in panels]
            repeat["panel-entry"] = [len(panels)]
            fill["panel-label"] = [string(panel["label"]) for panel in panels]
        else:
            fill["panel-label"] = [string(label) for label in task["captions"]]
        fill["window-title"] = [title]
        fill["heading"] = [string(task["heading"])]
    else:
        fill["window-title"] = [title]
        fill["logical-size"] = [str(size) for size in task["size"]]
        if root == "guided-app":
            choose["guided-layout"] = [model.pick("guided-layout", task["layout_request"])]
            controls = task["parts"]
            parts = [model.pick("guided-part", item["request"]) for item in controls]
            choose["guided-part"] = parts
            repeat["guided-part"] = [len(controls)]
            fill["widget-label"] = [string(item["label"]) for item in controls]
            for part, item in zip(parts, controls, strict=True):
                if part in {"part-search", "part-editor"}:
                    fill.setdefault("initial-text", []).append(string(item.get("initial", "")))
                if part == "part-editor":
                    choose.setdefault("text-mode", []).append(model.pick("text-mode", item["request"]))
                if part in {"part-slider", "part-stepper"}:
                    fill.setdefault("percent", []).append(str(item.get("value", 50)))
                if part in {"part-button", "part-check", "part-toggle"}:
                    fill.setdefault("enabled-or-checked", []).append(str(item.get("flag", True)).lower())
                if part == "part-button":
                    choose.setdefault("button-style", []).append(model.pick("button-style", item["request"]))
    return {"choose": choose, "fill": fill, "repeat": repeat}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("grammar", type=Path)
    parser.add_argument("task", type=Path)
    parser.add_argument("--model", required=True, type=Path, help="already-local Transformers model directory")
    parser.add_argument("--device", choices=["cpu", "mps"], default="cpu")
    args = parser.parse_args()
    grammar = args.grammar.read_text(encoding="utf-8")
    task = json.loads(args.task.read_text(encoding="utf-8"))
    model = LocalChoices(args.model.resolve(strict=True), grammar, args.device)
    try:
        plan = plan_for(model, task)
    finally:
        print(json.dumps(model.trace, ensure_ascii=False, indent=2), file=sys.stderr)
    print(expand(grammar, **plan), end="")


if __name__ == "__main__":
    main()
