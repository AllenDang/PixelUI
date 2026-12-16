"""Extract PixelUI's reachable public signatures from pinned rustdoc JSON.

Only development tooling uses rustdoc's JSON mode. The generated GBNF is the
consumer artifact; it includes its reference and needs no rustdoc or source.
"""

import argparse
import json
import os
import platform
import re
import subprocess
import tomllib
import uuid
from collections import defaultdict
from functools import cache
from pathlib import Path

from example_probes import ROOT

BEGIN = "# === BEGIN GENERATED PUBLIC API ===\n"
END = "# === END GENERATED PUBLIC API ===\n"
PLATFORMS = ("macos", "linux", "windows")
TARGETS = {"apple-darwin": "macos", "unknown-linux-gnu": "linux", "pc-windows-msvc": "windows"}
# Find the smallest tested enabling feature sets, including combinations where
# one feature augments an existing type. all-features closes the union.
PROFILES = (
    (), ("widgets",), ("text-edit",), ("text-widgets",), ("desktop-services",),
    ("accessibility",), ("accessibility", "text-widgets"), ("appkit-client",),
    ("perf-tools",), ("pixel-font-zh-hans",), ("time-zones",),
    ("appkit-client", "desktop-services", "accessibility", "text-widgets", "pixel-font-zh-hans"),
)
EXPERIMENTS = {
    "macos": (("macos-native-shell-experiment",),),
    "linux": (
        ("linux-native-shell-experiment",),
        ("linux-native-shell-experiment", "desktop-services"),
        ("linux-native-shell-experiment", "accessibility", "desktop-services"),
    ),
    "windows": (),
}
ALL = ("all-features",)


def tagged(value):
    (tag, data), = value.items()
    return tag, data


def join_angle(values):
    return "<" + ",".join(values) + ">" if values else ""


def note(item):
    doc = item["docs"] or ""
    paragraph = " ".join(doc.split("\n\n", 1)[0].split())
    paragraph = re.sub(r"\[(`?[^\]]+`?)\](?:\([^)]*\))?", r"\1", paragraph).replace("`", "")
    # Keep whole short contracts; longer workflows belong to the usage notes.
    return " — " + paragraph if paragraph and len(paragraph) <= 115 else ""


class Rustdoc:
    def __init__(self, data):
        if data["format_version"] != 57:
            raise ValueError(f"unexpected rustdoc schema {data['format_version']}; use the repository toolchain")
        self.data = data
        self.index = data["index"]
        self.paths = data["paths"]
        self.exports = list(self.walk(data["root"], (), False))
        self.aliases = {item["id"]: path[-1] for path, item, _, _ in self.exports}

    def item(self, key):
        return self.index[str(key)]

    def walk(self, key, prefix, hidden, alias=None):
        item = self.index.get(str(key))
        if item is None:
            # The Linux diagnostics explicitly re-export SCTK types. These are
            # external aliases, not owners of additional PixelUI methods.
            if alias is None:
                raise ValueError(f"missing reachable item {key}")
            yield (*prefix, alias), {"id": key, "docs": None, "attrs": [], "deprecation": None}, "external", self.paths[str(key)]["path"]
            return
        if item["crate_id"] != 0 or item["visibility"] != "public":
            return
        hidden = hidden or any(a.get("other") == "#[doc(hidden)]" for a in item["attrs"] if isinstance(a, dict))
        kind, value = tagged(item["inner"])
        path = (*prefix, alias or item["name"])
        if kind == "use":
            if value["id"] is None or value["is_glob"]:
                raise ValueError(f"public use needs explicit export names: {value}")
            yield from self.walk(value["id"], prefix, hidden, value["name"])
        elif kind == "module":
            if not value["is_crate"]:
                yield path, item, "module-hidden" if hidden else kind, value
            for child in value["items"]:
                yield from self.walk(child, path, hidden)
        else:
            yield path, item, kind + ("-hidden" if hidden else ""), value

    def path(self, data):
        name = self.aliases.get(data["id"], data["path"])
        full = self.paths.get(str(data["id"]), {}).get("path", [])
        if full and full[0] not in {"pixelui", "core", "alloc", "std"}:
            name = "::".join(full)
            # Dependency implementations often sit in private submodules.
            # Keep the name callers use if rustdoc printed an explicit path.
            if "::" in data["path"] and not data["path"].startswith("crate::"):
                name = data["path"]
        elif full and full[-2:] in (["error", "Error"], ["fmt", "Error"]):
            name = "std::" + "::".join(full[-2:])
        else:
            name = name.rsplit("::", 1)[-1]
        return name + self.args(data["args"])

    def args(self, data):
        if data is None:
            return ""
        kind, value = tagged(data)
        if kind == "angle_bracketed":
            args = []
            for arg in value["args"]:
                name, inner = tagged(arg)
                match name:
                    case "type": args.append(self.ty(inner))
                    case "lifetime": args.append(inner)
                    case "const": args.append(inner["expr"])
                    case "infer": args.append("_")
                    case _: raise ValueError(f"unknown generic argument {arg}")
            for c in value["constraints"]:
                name, binding = tagged(c["binding"])
                if name != "equality":
                    raise ValueError(f"unknown associated constraint {c}")
                ty_kind, ty = tagged(binding)
                if ty_kind != "type":
                    raise ValueError(f"unknown associated type {binding}")
                args.append(c["name"] + self.args(c["args"]) + "=" + self.ty(ty))
            return join_angle(args)
        if kind == "parenthesized":
            output = value["output"]
            return "(" + ",".join(map(self.ty, value["inputs"])) + ")" + ("->" + self.ty(output) if output else "")
        raise ValueError(f"unknown generic arguments {data}")

    def bounds(self, bounds):
        values = []
        for bound in bounds:
            tag, data = tagged(bound)
            match tag:
                case "trait_bound":
                    prefix = {"none": "", "maybe": "?", "maybe_const": "~const "}[data["modifier"]]
                    params = self.params(data["generic_params"])
                    values.append(("for" + params + " " if params else "") + prefix + self.path(data["trait"]))
                case "outlives": values.append(data)
                case _: raise ValueError(f"unknown bound {bound}")
        return "+".join(values)

    def ty(self, data):
        kind, value = tagged(data)
        match kind:
            case "resolved_path": return self.path(value)
            case "generic" | "primitive": return value
            case "borrowed_ref":
                lifetime = value["lifetime"]
                return "&" + (lifetime + " " if lifetime else "") + ("mut " if value["is_mutable"] else "") + self.ty(value["type"])
            case "raw_pointer": return ("*mut " if value["is_mutable"] else "*const ") + self.ty(value["type"])
            case "tuple": return "(" + ",".join(map(self.ty, value)) + ("," if len(value) == 1 else "") + ")"
            case "slice": return "[" + self.ty(value) + "]"
            case "array": return "[" + self.ty(value["type"]) + ";" + str(value["len"]) + "]"
            case "impl_trait": return "impl " + self.bounds(value)
            case "dyn_trait":
                traits = [self.path(x["trait"]) for x in value["traits"]]
                if value["lifetime"]:
                    traits.append(value["lifetime"])
                return "dyn " + "+".join(traits)
            case "qualified_path":
                base = self.ty(value["self_type"])
                trait = value["trait"]
                if trait and trait["path"]:
                    base = f"<{base} as {self.path(trait)}>"
                return base + "::" + value["name"] + self.args(value["args"])
            case "infer": return "_"
            case _: raise ValueError(f"unhandled public Rust type {data}")

    def params(self, values):
        params = []
        for param in values:
            name = param["name"]
            kind, value = tagged(param["kind"])
            match kind:
                case "lifetime":
                    params.append(name + (":" + "+".join(value["outlives"]) if value["outlives"] else ""))
                case "type":
                    if not value["is_synthetic"]:
                        bounds = self.bounds(value["bounds"])
                        params.append(name + (":" + bounds if bounds else "") + ("=" + self.ty(value["default"]) if value["default"] else ""))
                case "const":
                    params.append(f"const {name}:{self.ty(value['type'])}" + ("=" + value["default"] if value["default"] else ""))
                case _: raise ValueError(f"unknown parameter {param}")
        return join_angle(params)

    def where(self, generics):
        result = []
        for predicate in generics["where_predicates"]:
            kind, value = tagged(predicate)
            if kind != "bound_predicate":
                raise ValueError(f"unknown where predicate {predicate}")
            params = self.params(value["generic_params"])
            result.append(("for" + params + " " if params else "") + self.ty(value["type"]) + ":" + self.bounds(value["bounds"]))
        return " where " + ",".join(result) if result else ""

    def structure(self, kind, value):
        if kind == "tuple":
            parts = [self.ty(self.item(key)["inner"]["struct_field"]) if key is not None else "private" for key in value]
            return "(" + ",".join(parts) + ")"
        if kind in {"plain", "struct"}:
            values = [self.item(key) for key in value["fields"]]
            fields = [i["name"] + ":" + self.ty(i["inner"]["struct_field"]) for i in values]
            if value["has_stripped_fields"]:
                fields.append("private fields")
            return "{" + ",".join(fields) + "}"
        raise ValueError(f"unknown struct layout {kind}")

    def declaration(self, kind, value, name):
        if kind == "external":
            return "re-export " + name + " = " + "::".join(value)
        generics = value.get("generics", {"params": [], "where_predicates": []})
        params = self.params(generics["params"])
        where = self.where(generics)
        match kind:
            case "function":
                sig = value["sig"]
                inputs = []
                for arg, ast in sig["inputs"]:
                    typ = self.ty(ast)
                    if arg == "self" and typ in {"Self", "&Self", "&mut Self"}:
                        inputs.append(typ.replace("Self", "self"))
                    else:
                        inputs.append(arg + ":" + typ)
                output = "->" + self.ty(sig["output"]) if sig["output"] else ""
                modifiers = "".join(k + " " for k in ("const", "unsafe", "async") if value["header"][f"is_{k}"])
                return modifiers + f"fn {name}{params}(" + ",".join(inputs) + ")" + output + where
            case "struct":
                body = value["kind"]
                return f"struct {name}{params}" + ("" if body == "unit" else self.structure(*tagged(body))) + where
            case "enum" | "trait":
                bounds = self.bounds(value.get("bounds", []))
                return ("unsafe " if value.get("is_unsafe") else "") + kind + " " + name + params + (":" + bounds if bounds else "") + where
            case "variant":
                body = value["kind"]
                return name + ("" if body == "plain" else self.structure(*tagged(body)))
            case "assoc_type" | "type_alias":
                bounds = self.bounds(value.get("bounds", []))
                default = value.get("type")
                return "type " + name + params + (":" + bounds if bounds else "") + ("=" + self.ty(default) if default else "") + where
            case "constant" | "assoc_const":
                const = value.get("value") or value.get("const", {}).get("expr")
                return "const " + name + ":" + self.ty(value["type"]) + ("=" + const if const else "")
            case "module": return "mod " + name
            case _: raise ValueError(f"unhandled public declaration {kind}: {name}")

    def records(self):
        def row(owner, hidden, kind, value, name, item):
            decl = self.declaration(kind, value, name)
            if item.get("deprecation"):
                decl += " [deprecated]"
            return (owner, hidden, decl + note(item))

        for path, item, kind, data in self.exports:
            hidden = kind.endswith("-hidden")
            kind = kind.removesuffix("-hidden")
            if kind == "external":
                yield row("::".join(path[:-1]), True, kind, data, path[-1], item)
                continue
            owner = "::".join(path[:-1])
            qualified = "::".join(path)
            name = path[-1]
            if kind == "enum" and all(self.item(i)["inner"]["variant"]["kind"] == "plain" for i in data["variants"]):
                # Keep variant records separate when their cfgs can differ.
                attrs = [self.item(i)["attrs"] for i in data["variants"]]
                if not any(attrs):
                    yield (owner, hidden, self.declaration(kind, data, name) + " {" + ",".join(self.item(i)["name"] for i in data["variants"]) + "}" + note(item))
                else:
                    yield row(owner, hidden, kind, data, name, item)
                    for i in data["variants"]:
                        variant = self.item(i)
                        yield row(qualified, hidden, "variant", variant["inner"]["variant"], variant["name"], variant)
            else:
                yield row(owner, hidden, kind, data, name, item)
                for i in data.get("variants", []) + (data["items"] if kind == "trait" else []):
                    member = self.item(i)
                    yield row(qualified, hidden, *tagged(member["inner"]), member["name"], member)
            traits = []
            for key in data.get("impls", []):
                impl = self.item(key)
                body = impl["inner"]["impl"]
                if impl["crate_id"] != 0 or body["is_synthetic"] or body["blanket_impl"] is not None:
                    continue
                # rustdoc also attaches From<T> to T for its reverse lookup.
                # Only list impls actually provided by this owner.
                if body["for"].get("resolved_path", {}).get("id") != item["id"]:
                    continue
                trait = body["trait"]
                if trait:
                    if trait["path"] not in {"TrivialClone", "StructuralPartialEq"}:
                        assoc = [self.item(i) for i in body["items"] if "assoc_type" in self.item(i)["inner"]]
                        traits.append(self.path(trait) + (" {" + "; ".join(self.declaration("assoc_type", a["inner"]["assoc_type"], a["name"]) for a in assoc) + "}" if assoc else ""))
                else:
                    for key in body["items"]:
                        member = self.item(key)
                        if member["visibility"] == "public":
                            yield row(qualified, hidden, *tagged(member["inner"]), member["name"], member)
            if traits:
                yield (qualified, hidden, "impl " + ", ".join(sorted(set(traits))))


@cache
def requirements(specs):
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["features"]

    def closure(spec):
        if spec == ALL:
            return set(cargo)
        all_features = set(spec)
        stack = list(spec)
        while stack:
            for feat in cargo.get(stack.pop(), []):
                if feat in cargo and feat not in all_features:
                    stack.append(feat)
                    all_features.add(feat)
        return all_features

    minimal = [spec for spec in specs if not any(closure(other) < closure(spec) for other in specs)]
    return " or ".join("+".join(spec) for spec in sorted(minimal))


def platform_for_target(target):
    if target:
        for suffix, name in TARGETS.items():
            if target.endswith(suffix):
                return name
        raise ValueError(f"unsupported inventory target {target}")
    return {"Darwin": "macos", "Linux": "linux", "Windows": "windows"}[platform.system()]


def capture(target=None):
    name = platform_for_target(target)
    env = os.environ | {"RUSTC_BOOTSTRAP": "pixelui"}
    target_dir = Path(env.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    raw = target_dir / (target or "") / "doc/pixelui.json"
    available = defaultdict(list)
    for spec in (*PROFILES, *EXPERIMENTS[name], ALL):
        command = ["cargo", "rustdoc", "--locked", "--lib", "--no-default-features"]
        if target:
            command += ["--target", target]
        if spec:
            command += ["--all-features"] if spec == ALL else ["--features", ",".join(spec)]
        # Profiles write to the same doc path. A fresh final-crate cfg forces
        # rustdoc to emit the current profile, without rebuilding dependencies.
        command += ["--", "-Z", "unstable-options", "--output-format", "json", "--document-hidden-items", "--cfg", f'gbnf_snapshot="{uuid.uuid4().hex}"']
        subprocess.run(command, cwd=ROOT, env=env, check=True)
        doc = Rustdoc(json.loads(raw.read_text(encoding="utf-8")))
        for record in doc.records():
            available[record].append(spec)
    return {"platform": name, "records": sorted([owner, hidden, decl, requirements(tuple(specs))] for (owner, hidden, decl), specs in available.items())}


# The legend is part of the grammar. Decode aliases before coverage comparison.
FEATURE_CODES = {"w": "widgets", "te": "text-edit", "tw": "text-widgets", "ds": "desktop-services",
                 "ax": "accessibility", "ak": "appkit-client", "perf": "perf-tools", "tz": "time-zones",
                 "lx": "linux-native-shell-experiment", "mx": "macos-native-shell-experiment"}

IMPL_CODES = {
    "impl @value": "impl Clone, Copy, Debug, Eq, PartialEq",
    "impl @default": "impl Clone, Copy, Debug, Default, Eq, PartialEq",
    "impl @own": "impl Clone, Debug, Eq, PartialEq",
    "impl @ordered": "impl Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd",
    "impl @error": "impl Clone, Copy, Debug, Display, Eq, PartialEq, std::error::Error",
}


def feature_codes(features, aliases):
    return re.sub(r"[a-z][a-z-]*", lambda match: aliases.get(match[0], match[0]), features)

PATH_CODES = {"w": "widgets", "d": "desktop", "l": "layout", "s": "scene",
              "t": "text", "c": "controls", "r": "raster", "i": "input"}


def owner_path(name):
    if name == "pixelui" or name.startswith("pixelui::"):
        return name
    first, separator, rest = name.partition("::")
    return f"pixelui::{PATH_CODES.get(first, first)}{separator}{rest}"

def heading_fields(line):
    prefix = next((p for p in ("#@", "# @ ") if line.startswith(p)), None)
    return line[len(prefix):].split("|") if prefix else None



def format_reference(snapshots):
    if sorted(s["platform"] for s in snapshots) != sorted(PLATFORMS):
        raise ValueError("publishing the reference needs macOS, Linux GNU, and Windows MSVC inventories")
    availability = defaultdict(set)
    for snapshot in snapshots:
        for row in snapshot["records"]:
            availability[tuple(row)].add(snapshot["platform"])
    groups = defaultdict(list)
    for (owner, hidden, decl, features), platforms in availability.items():
        platform = "" if len(platforms) == len(PLATFORMS) else "+".join(sorted(platforms))
        groups[owner, hidden, platform, features].append(decl)
    lines = [BEGIN.rstrip(),
             "# #@path|targets|features. Empty targets = all; empty features = no gate.",
             "# Path prefixes: " + ", ".join(f"{code}={module}" for code, module in PATH_CODES.items()) + ".",
             "# Features: " + ", ".join(f"{code}={feature}" for code, feature in FEATURE_CODES.items()) + ".",
             "# Methods/variants belong to their type heading. Private fields are not literal inputs.",
             *(f"# {code} = {full.removeprefix('impl ')}" for code, full in IMPL_CODES.items()),
             "# diagnostic = doc-hidden, not for ordinary apps."]
    codes = {feature: code for code, feature in FEATURE_CODES.items()}
    impl_codes = {full: code for code, full in IMPL_CODES.items()}
    path_codes = {module: code for code, module in PATH_CODES.items()}
    for (owner, hidden, platform, features), entries in sorted(groups.items()):
        first, separator, rest = owner.removeprefix("pixelui::").partition("::")
        path = path_codes.get(first, first) + separator + rest
        heading = f"#@{path}|{platform}|{feature_codes(features, codes)}"
        if hidden:
            heading += "|diagnostic"
        lines += [heading, *("#" + impl_codes.get(entry, entry) for entry in sorted(entries))]
    lines.append(END.rstrip())
    return "\n".join(lines) + "\n"


def reference_in(text):
    if BEGIN not in text or END not in text:
        raise ValueError("the canonical grammar has no public API reference")
    return BEGIN + text.split(BEGIN, 1)[1].split(END, 1)[0] + END


def check_reference(snapshot, reference):
    expected = {tuple(row) for row in snapshot["records"]}
    actual = set()
    applies = False
    for line in reference.splitlines():
        if line == END.rstrip():
            break
        if heading := heading_fields(line):
            owner, platforms, features, *hidden = heading
            owner = owner_path(owner)
            features = feature_codes(features, FEATURE_CODES)
            applies = platforms in {"", "*", "all"} or snapshot["platform"] in platforms.split("+")
        elif applies and line.startswith("#"):
            entry = line[1:].lstrip()
            actual.add((owner, bool(hidden), IMPL_CODES.get(entry, entry), "" if features == "-" else features))
    if actual != expected:
        for kind, difference in [("missing", expected - actual), ("stale", actual - expected)]:
            for record in sorted(difference)[:30]:
                print(kind, *record)
        raise SystemExit(f"public API drift on {snapshot['platform']}: {len(expected - actual)} missing, {len(actual - expected)} stale")
    print(f"{snapshot['platform']}: {len(expected)} public declarations, methods, variants, or trait groups match")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    snapshot = sub.add_parser("snapshot")
    snapshot.add_argument("--target")
    snapshot.add_argument("--out", type=Path, required=True)
    check = sub.add_parser("check")
    check.add_argument("--target")
    check.add_argument("--snapshot", type=Path)
    merge = sub.add_parser("merge")
    merge.add_argument("snapshots", nargs=3, type=Path)
    merge.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.operation == "snapshot":
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(capture(args.target), ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    elif args.operation == "merge":
        args.out.write_text(format_reference([json.loads(p.read_text(encoding="utf-8")) for p in args.snapshots]), encoding="utf-8")
    else:
        data = json.loads(args.snapshot.read_text(encoding="utf-8")) if args.snapshot else capture(args.target)
        check_reference(data, reference_in((ROOT / "docs/api/pixelui.gbnf").read_text(encoding="utf-8")))


if __name__ == "__main__":
    main()
