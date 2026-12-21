"""Measure PixelUI versus CPUI, or PixelUI's two presenters, on a visible 2× macOS display."""

import argparse
import json
import os
import platform
import re
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tools/footprint"
TARGET = ROOT / "target"
PIXELUI_BINARY = TARGET / "release/footprint_probe"
CPUI_PEER = TARGET / "footprint-build/cpui"
CPUI_BINARY = CPUI_PEER / "target/release/cpui_footprint_probe"
MIB = 1024 * 1024
GEOMETRY = (1600, 1200, 2.0)
CASES = ("blank", "text", "redraw")
STARTUP = 2
STEADY = 6
DURATION = 5


def output(*command, cwd=ROOT):
    return subprocess.check_output(command, cwd=cwd, text=True).strip()


def build_pixelui(offline, ab):
    features = "perf-tools,macos-iosurface-experiment" if ab else "perf-tools"
    flags = ["--offline"] if offline else []
    subprocess.run(["cargo", "build", *flags, "--locked", "--release", "--target-dir", TARGET,
                    "--manifest-path", ROOT / "tools/example-probes/Cargo.toml", "--features", features,
                    "--bin", "footprint_probe"], cwd=ROOT, check=True)


def build_cpui(cpui, offline):
    flags = ["--offline"] if offline else []
    peer = CPUI_PEER
    peer.mkdir(parents=True, exist_ok=True)
    # Seed from CPUI's lock (Cargo adds the standalone peer to the copied lock). Use its native
    # release profile, with no writes to the CPUI checkout.
    (peer / "Cargo.lock").write_bytes((cpui / "Cargo.lock").read_bytes())
    release = re.search(r"^\[profile\.release\]\n.*?(?=^\[(?!profile\.release\.)|\Z)",
                        (cpui / "Cargo.toml").read_text(), re.MULTILINE | re.DOTALL)
    if release is None:
        raise ValueError("CPUI checkout has no release profile")
    manifest = peer / "Cargo.toml"
    manifest.write_text(f'''[package]
name = "cpui-footprint-peer"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[[bin]]
name = "cpui_footprint_probe"
path = {json.dumps(str(FIXTURES / 'cpui.rs'))}

[dependencies]
cpui = {{ path = {json.dumps(str(cpui / 'crates/cpui'))} }}

{release[0]}''')
    subprocess.run(["cargo", "build", *flags, "--release", "--manifest-path", manifest,
                    "--target-dir", peer / "target"], cwd=ROOT, check=True)


def parse_footprint(text):
    values = dict(re.findall(r"^\s*(phys_footprint(?:_peak)?):[ \t]+([0-9]+)\b", text, re.MULTILINE))
    if len(values) != 2 or min(map(int, values.values())) <= 0:
        raise ValueError("footprint did not report positive physical footprint and peak")
    return int(values["phys_footprint"]), int(values["phys_footprint_peak"])


def trace_event(line):
    fields = line.split()
    match fields:
        case ["probe", "presenter", name]:
            return "presenter", name
        case ["probe", "geometry", w, h, scale]:
            return "geometry", (int(w), int(h), float(scale))
        case ["probe", "present"] | ["cpui:", "frame", "drawn=true", *_]:
            return "present", True
        case ["probe", "focus", value] | ["cpui:", "event", "Focused", value]:
            return "focus", value == "true"
        case ["probe", "occluded", value] | ["cpui:", "event", "Occluded", value]:
            return "occluded", value == "true"
        case ["probe", "input"] | ["cpui:", "event", "MouseInput" | "MouseWheel" | "KeyboardInput"]:
            return "input", True
        case _:
            return None


def qualify(case, events, expected_presenter=None):
    geometry, focused, occluded = None, False, False
    startup_geometry = set()
    target_presented = False
    presenters = set()
    counts = [0] * DURATION

    def require_ready():
        if not focused or occluded or geometry != GEOMETRY or not target_presented:
            raise ValueError("expected a focused, unoccluded 1600×1200 window at 2× by startup")

    for at, name, value in events:
        if at >= STARTUP:
            require_ready()
        if name == "input":
            raise ValueError("the probe received user input")
        if name == "geometry":
            geometry = value
        elif name == "focus":
            focused = value
        elif name == "occluded":
            occluded = value
        elif name == "presenter":
            presenters.add(value)
        elif name == "present":
            if at < STARTUP:
                startup_geometry.add(geometry)
                target_presented |= geometry == GEOMETRY
            if STEADY <= at < STEADY + DURATION:
                counts[int(at - STEADY)] += 1
        if at >= STARTUP:
            require_ready()
    require_ready()
    if expected_presenter is not None and presenters != {expected_presenter}:
        raise ValueError(f"expected presenter {expected_presenter}, trace reported {sorted(presenters)}")
    if case == "redraw":
        if any(n < 45 or n > 65 for n in counts):
            raise ValueError(f"redraw workload did not sustain the expected ~60 Hz: {counts}")
    elif any(counts):
        raise ValueError(f"unexpected idle presents: {counts}")
    return counts, startup_geometry == {GEOMETRY}


def collect(binary, case, at, folder, presenter=None):
    folder.mkdir()
    env = {**os.environ, "PIXELUI_FOOTPRINT_AT": at, "CPUI_TRACE": "1"}
    if presenter is not None:
        env["PIXELUI_MACOS_PRESENTER"] = presenter
    start = time.monotonic()
    events, samples = [], []
    with (folder / "trace.log").open("w") as trace, subprocess.Popen(
        [binary, case], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        text=True, encoding="utf-8", errors="replace",
    ) as child:
        def read_trace():
            for line in child.stderr:
                offset = time.monotonic() - start
                trace.write(f"{offset:8.4f} {line}")
                if event := trace_event(line):
                    events.append((offset, *event))

        reader = threading.Thread(target=read_trace)
        reader.start()
        try:
            for second in (STARTUP, *range(STEADY, STEADY + DURATION)):
                time.sleep(max(0, start + second - time.monotonic()))
                sampled = time.monotonic() - start
                report = subprocess.check_output(
                    ["/usr/bin/footprint", "-p", str(child.pid), "-f", "bytes", "--noCategories"],
                    text=True, timeout=1,
                )
                now, peak = parse_footprint(report)
                completed = time.monotonic() - start
                if completed >= second + 1:
                    raise ValueError(f"sample missed its second ({second})")
                samples.append({"seconds": sampled, "completed_seconds": completed,
                                "footprint_bytes": now, "peak_bytes": peak})
            time.sleep(max(0, start + STEADY + DURATION - time.monotonic()))
            if child.poll() is not None:
                raise ValueError(f"fixture exited early ({child.returncode})")
        finally:
            end = time.monotonic() - start
            child.kill()
            child.wait()
            reader.join()
            (folder / "samples.json").write_text(json.dumps(samples, indent=2) + "\n")
    counts, startup_same_scale = qualify(case, [event for event in events if event[0] <= end], presenter)
    values = [s["footprint_bytes"] for s in samples[1:]]
    return {"startup_peak_bytes": samples[0]["peak_bytes"] if case != "redraw" else None,
            "startup_target_geometry_only": startup_same_scale,
            "steady_median_bytes": statistics.median(values), "steady_sample_max_bytes": max(values),
            "peak_through_last_sample_bytes": samples[-1]["peak_bytes"], "frames_per_second": counts}


def revision(folder):
    return {"commit": output("git", "rev-parse", "HEAD", cwd=folder),
            "dirty": bool(output("git", "status", "--short", cwd=folder))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pixelui-ab", action="store_true", help="compare softbuffer and IOSurface in one PixelUI binary; does not need CPUI")
    parser.add_argument("--case", action="append", choices=CASES, help="select a case (repeatable); defaults to all three")
    parser.add_argument("--cpui", type=Path, default=ROOT.parent / "cpui")
    parser.add_argument("--output", required=True, type=Path, help="new directory for samples and traces")
    parser.add_argument("--at", help="override the global logical position (x,y); must be on a 2× screen")
    parser.add_argument("--offline", action="store_true", help="build only from cached Cargo packages")
    parser.add_argument("--skip-build", action="store_true", help="reuse the already built fixtures")
    parser.add_argument("--runs", type=int, default=1, help="number of runs per variant and case")
    args = parser.parse_args()
    if sys.platform != "darwin" or args.runs < 1:
        parser.error("requires macOS and at least one run")
    cpui = None if args.pixelui_ab else args.cpui.resolve(strict=True)
    at = args.at or output("swift", str(FIXTURES / "display.swift"))
    if not re.fullmatch(r"-?[0-9]+,-?[0-9]+", at):
        parser.error("position must be a pair of logical coordinates (x,y)")
    if not args.skip_build:
        build_pixelui(args.offline, args.pixelui_ab)
        if cpui is not None:
            build_cpui(cpui, args.offline)
    if args.pixelui_ab:
        apps = {name: (PIXELUI_BINARY, name) for name in ("softbuffer", "iosurface")}
    else:
        apps = {"pixelui": (PIXELUI_BINARY, "softbuffer"), "cpui": (CPUI_BINARY, None)}
    for path, _ in apps.values():
        path.resolve(strict=True)
    args.output.mkdir(parents=True)
    report = {"os": output("sw_vers", "-productVersion"), "chip": output("sysctl", "-n", "machdep.cpu.brand_string"),
              "arch": platform.machine(), "rustc": output("rustc", "--version"), "position": at,
              "pixelui": revision(ROOT), "reused_binaries": args.skip_build, "runs": [],
              "mode": "pixelui-ab" if args.pixelui_ab else "pixelui-vs-cpui"}
    if cpui is not None:
        report["cpui"] = revision(cpui)
    print("A window will open for each run. Leave it visible and focused; do not interact with it.", flush=True)
    print(f"{'variant / case':<20} {'startup peak':>14} {'steady median':>15} {'steady max':>13}   presents/s")
    failed = False
    for run in range(1, args.runs + 1):
        for case in dict.fromkeys(args.case or CASES):
            for name in apps if run % 2 else reversed(apps):
                path, presenter = apps[name]
                folder = args.output / f"{run}-{name}-{case}"
                try:
                    stats = collect(path, case, at, folder, presenter)
                except (OSError, ValueError, subprocess.SubprocessError) as error:
                    print(f"{name} / {case}: invalid ({error}); see {folder}", flush=True)
                    stats = {"error": str(error)}
                    failed = True
                else:
                    startup = stats["startup_peak_bytes"]
                    startup = "—" if startup is None else f"{startup / MIB:.2f}"
                    if startup != "—" and not stats["startup_target_geometry_only"]:
                        startup += "*"
                    print(f"{name + ' / ' + case:<20} {startup:>14} {stats['steady_median_bytes'] / MIB:>15.2f} "
                          f"{stats['steady_sample_max_bytes'] / MIB:>13.2f}   {stats['frames_per_second']}", flush=True)
                report["runs"].append({"run": run, "toolkit": name if cpui else "pixelui",
                                       "presenter": presenter, "case": case, **stats})
                (args.output / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"Memory in MiB (physical footprint, not RSS). Results: {args.output / 'summary.json'}")
    print("* The startup peak includes an initial present at a different size/scale.")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
