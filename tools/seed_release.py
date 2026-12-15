"""Compare native seed sizes and smoke-test the unpacked staging archive."""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from seed_window_probe import observe

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target" / "seed-release"
EXE = "pixelui.exe" if sys.platform == "win32" else "pixelui"
PROFILES = ("release", "release-s", "release-z")


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, errors="replace")


def imports(binary):
    if sys.platform == "darwin":
        result = output("otool", "-L", binary)
        paths = [line.strip().split(" (")[0] for line in result.splitlines()[1:]]
        if not all(
            path.startswith(("/System/Library/", "/usr/lib/")) for path in paths
        ):
            raise ValueError(f"unexpected macOS runtime dependency: {paths}")
        metadata = output("otool", "-l", binary)
        if not re.search(r"^\s*minos 13\.0\s*$", metadata, re.MULTILINE):
            raise ValueError("macOS executable has unexpected deployment target")
        return result
    if sys.platform == "linux":
        result = output("ldd", binary)
        metadata = output("readelf", "--version-info", binary)
        glibc = {
            tuple(map(int, v.split(".")))
            for v in re.findall(r"GLIBC_(\d+(?:\.\d+)+)", metadata)
        }
        if "not found" in result or not glibc or max(glibc) > (2, 35):
            raise ValueError(
                f"unexpected Linux runtime requirements: {result}; glibc: {sorted(glibc)}"
            )
        return (
            result
            + f"\nMaximum imported glibc symbol version: {'.'.join(map(str, max(glibc)))}\n"
        )
    if sys.platform == "win32":
        vswhere = (
            Path(os.environ["ProgramFiles(x86)"])
            / "Microsoft Visual Studio/Installer/vswhere.exe"
        )
        tools = output(
            vswhere,
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-find",
            r"VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe",
        ).splitlines()
        dumpbin = next(Path(tool) for tool in tools if Path(tool).is_file())
        return output(dumpbin, "/DEPENDENTS", binary)
    raise ValueError(f"unsupported native build platform: {sys.platform}")


def pack(archive, contents):
    with zipfile.ZipFile(archive, "w") as package:
        member = zipfile.ZipInfo(EXE)
        member.create_system = 3  # Unix mode, independent of the build host.
        member.external_attr = 0o100755 << 16
        package.writestr(
            member, contents, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9
        )


def build():
    OUT.mkdir(parents=True, exist_ok=True)
    toolchain = output("rustc", "-Vv")
    host = re.search(r"^host: (\S+)$", toolchain, re.MULTILINE)[1]
    sizes = []
    for profile in PROFILES:
        cmd = (
            "cargo",
            "build",
            "--locked",
            "--profile",
            profile,
            "--bin",
            "pixelui",
            "--target",
            host,
            "--target-dir",
            ROOT / "target",
        )
        subprocess.run(cmd, check=True, cwd=ROOT)
        binary = ROOT / "target" / host / profile / EXE
        contents = binary.read_bytes()
        archive = OUT / f"{profile}.zip"
        pack(archive, contents)
        sizes.append(
            {
                "profile": profile,
                "archive": archive.name,
                "exe_bytes": len(contents),
                "runtime_bytes": len(contents),
                "zip_bytes": archive.stat().st_size,
                "exe_sha256": hashlib.sha256(contents).hexdigest(),
            }
        )
        (OUT / f"imports-{profile}.txt").write_text(imports(binary), encoding="utf-8")
    smallest = min(sizes, key=lambda variant: variant["runtime_bytes"])
    report = {
        "host": host,
        "rustc": toolchain,
        "smallest": smallest["profile"],
        "variants": sizes,
    }
    (OUT / "sizes.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    (OUT / "features.txt").write_text(
        output("cargo", "tree", "--locked", "--target", host, "-e", "features"),
        encoding="utf-8",
    )
    print(json.dumps(report, indent=2))


def smoke_environment(environ, platform):
    # Python exposes upper-case environment keys on Windows.
    env = {
        (key.upper() if platform == "win32" else key): value
        for key, value in environ.items()
        if not key.startswith(("DYLD_", "LD_LIBRARY_PATH", "LD_PRELOAD"))
    }
    if platform == "win32":
        system_root = Path(env.get("SYSTEMROOT") or env["WINDIR"])
        env["PATH"] = os.pathsep.join(map(str, (system_root / "System32", system_root)))
    return env


def smoke(archive):
    if archive is None:
        report = json.loads((OUT / "sizes.json").read_text(encoding="utf-8"))
        archive = OUT / f"{report['smallest']}.zip"
    with tempfile.TemporaryDirectory(prefix="pixelui-seed-") as temp:
        with zipfile.ZipFile(archive) as package:
            if package.namelist() != [EXE]:
                raise ValueError(f"expected only {EXE} in the seed archive")
            binary = Path(package.extract(EXE, temp))
            binary.chmod(0o755)
        # No checkout, target directory, or injected loader override required at runtime.
        method = observe(binary, smoke_environment(os.environ, sys.platform))
    print(f"{method}: {archive.name}: PASS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("build")
    commands.add_parser("smoke").add_argument("archive", nargs="?", type=Path)
    args = parser.parse_args()
    if args.command == "build":
        build()
    else:
        smoke(args.archive)


if __name__ == "__main__":
    main()
