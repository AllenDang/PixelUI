"""Build local Q01 comparison packages, not published artifacts."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
import zipfile

from example_probes import PROBE_MANIFEST
from s0_release import PROFILES, ROOT, imports, output

FONT = ROOT / "crates/pixelui-font-zh-hans"
MIB = 1024 * 1024


def add(package, name, contents, mode):
    member = zipfile.ZipInfo(name)
    member.create_system = 3
    member.external_attr = mode << 16
    package.writestr(member, contents, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", action="append", choices=PROFILES)
    parser.add_argument("--example", choices=("gallery", "s4_text_widgets"), default="gallery")
    parser.add_argument("--offline", action="store_true", help="require a populated Cargo cache")
    args = parser.parse_args()
    profiles = args.profile or PROFILES
    offline = ["--offline"] if args.offline else []
    suffix = ".exe" if sys.platform == "win32" else ""
    exe_name = f"pixelui-{args.example.replace('_', '-')}{suffix}"
    public = args.example == "gallery"
    manifest = [] if public else ["--manifest-path", PROBE_MANIFEST]
    target = ["--example" if public else "--bin", args.example]
    rustc = output("rustc", "-Vv")
    host = re.search(r"^host: (\S+)$", rustc, re.MULTILINE)[1]
    out = ROOT / "target/q01" / args.example
    out.mkdir(parents=True, exist_ok=True)
    variants = []
    for variant in ("system", "fusion-zh-hans"):
        features = "text-widgets,desktop-services,accessibility"
        if variant == "fusion-zh-hans":
            features += ",pixel-font-zh-hans"
        feature_report = out / f"features-{variant}.txt"
        feature_report.write_text(output("cargo", "tree", "--locked", *manifest, *offline, "--target", host,
                                         "--features", features, "-e", "normal,features"), encoding="utf-8")
        for profile in profiles:
            subprocess.run(["cargo", "build", "--locked", *manifest, *offline, "--profile", profile,
                            *target, "--features", features,
                            "--target", host, "--target-dir", ROOT / "target"], cwd=ROOT, check=True)
            source_name = args.example + suffix
            binary = ROOT / "target" / host / profile
            if public:
                binary /= "examples"
            binary /= source_name
            resources = {}
            if variant == "fusion-zh-hans":
                for path in [FONT / "OFL.txt", *sorted((FONT / "LICENSES").rglob("*.txt"))]:
                    resources[f"font-notices/{path.relative_to(FONT).as_posix()}"] = path.read_bytes()
            stem = f"{profile}-{variant}"
            (out / f"imports-{stem}.txt").write_text(imports(binary), encoding="utf-8")
            exe = binary.read_bytes()
            asset = next((FONT / "assets").glob("*.ttf")).read_bytes()
            if (asset in exe) != (variant == "fusion-zh-hans"):
                # Both comparison demos render mixed labels when the opt-in face is enabled.
                raise ValueError(f"bundled font did not match the feature selection for {stem}")
            archive = out / f"{stem}.zip"
            with zipfile.ZipFile(archive, "w") as package:
                add(package, exe_name, exe, 0o100755)
                for name, contents in resources.items():
                    add(package, name, contents, 0o100644)
            with zipfile.ZipFile(archive) as package:
                total = sum(info.file_size for info in package.infolist())
                if package.testzip() is not None:
                    raise ValueError(f"corrupt comparison package: {archive}")
            variants.append({
                "profile": profile, "font": variant, "archive": archive.name,
                "features": features.split(","), "exe_bytes": len(exe),
                "uncompressed_bytes": total, "zip_bytes": archive.stat().st_size,
                "exe_sha256": hashlib.sha256(exe).hexdigest(),
                "within_size_budget": len(exe) <= 12 * MIB and total <= 20 * MIB,
            })
    evidence = {"host": host, "rustc": rustc, "example": args.example,
                "status": "local comparison, not a release package; review linked dependencies separately",
                "variants": variants}
    result = json.dumps(evidence, indent=2) + "\n"
    (out / "sizes.json").write_text(result, encoding="utf-8")
    print(result, end="")


if __name__ == "__main__":
    main()
