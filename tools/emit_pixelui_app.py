"""Deterministically expand a named plan using only the published PixelUI GBNF.

This is a test/authoring helper for this file's small GBNF subset, not the
reference validator, an AI model, or a dependency of the emitted Rust app.
"""

import argparse
import json
import re
from collections import deque
from pathlib import Path

TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|\[(?:[^\]\\]|\\.)+\]|[a-z][a-z0-9-]*|\{\d+(?:,\d+)?\}|[?|]')
RULE = re.compile(r"^([a-z][a-z0-9-]*) ::= \(\n(.*?)^\)$", re.MULTILINE | re.DOTALL)


def productions(grammar):
    content = "\n".join(line for line in grammar.splitlines() if not line.startswith("#"))
    result = {}
    for name, body in RULE.findall(content):
        if name in result:
            raise ValueError(f"duplicate rule {name}")
        if TOKEN.sub("", body).strip():
            raise ValueError(f"unsupported expansion syntax in {name}")
        alternatives = [[]]
        for part in TOKEN.findall(body):
            if part == "|":
                alternatives.append([])
            else:
                alternatives[-1].append(part)
        result[name] = alternatives
    if len(result) != content.count(" ::= ") or "root" not in result:
        raise ValueError("expected the canonical parenthesized GBNF rules")
    return result


def expand(grammar, *, choose=None, fill=None, repeat=None):
    choices = {name: deque(values) for name, values in (choose or {}).items()}
    literals = {name: deque(values) for name, values in (fill or {}).items()}
    repeats = {name: deque(values) for name, values in (repeat or {}).items()}
    rules = productions(grammar)

    def emit(name):
        if literals.get(name):
            # Overrides are exact Rust token spellings. The reference parser,
            # not this expander, validates that the spelling matches the rule.
            return literals[name].popleft()
        alternatives = rules[name]
        branch = alternatives[0]
        if choices.get(name):
            value = choices[name].popleft()
            branch = next((tokens for tokens in alternatives if tokens == [value]), None)
            if branch is None:
                raise ValueError(f"unknown alternative {value!r} for {name}")
        out = []
        index = 0
        while index < len(branch):
            token = branch[index]
            index += 1
            count = 1
            if index < len(branch) and branch[index].startswith(("{", "?")):
                quantifier = branch[index]
                index += 1
                if quantifier == "?":
                    lower, upper = 0, 1
                else:
                    low, _, high = quantifier[1:-1].partition(",")
                    lower, upper = int(low), int(high or low)
                count = repeats[token].popleft() if repeats.get(token) else lower
                if not isinstance(count, int) or not lower <= count <= upper:
                    raise ValueError(f"repetition {count} outside {lower}..={upper} for {token}")
            for _ in range(count):
                if token.startswith('"'):
                    out.append(json.loads(token))
                elif token.startswith("["):
                    out.append("A" if token[1] == "^" else token[1])
                else:
                    out.append(emit(token))
        return "".join(out)

    result = emit("root")
    for settings in (choices, literals, repeats):
        if remaining := [name for name, values in settings.items() if values]:
            raise ValueError(f"unused plan settings: {', '.join(remaining)}")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("grammar", type=Path)
    parser.add_argument("plan", type=Path, help="JSON object with choose, fill and repeat maps")
    args = parser.parse_args()
    source = expand(args.grammar.read_text(encoding="utf-8"), **json.loads(args.plan.read_text(encoding="utf-8")))
    print(source, end="")


if __name__ == "__main__":
    main()
