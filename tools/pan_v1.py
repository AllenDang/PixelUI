"""Measure one pan-v1 native run and retain its frame and process samples (macOS/Linux)."""

import argparse
import hashlib
import json
import math
import os
import platform
import subprocess
import sys
import threading
import time
from pathlib import Path

BILLION = 1_000_000_000
MIB = 1024 * 1024
FPS = 60


def need(ok, message):
    if not ok:
        raise ValueError(message)


def process_sample(pid):
    if sys.platform == "linux":
        tail = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        cpu = (int(tail[11]) + int(tail[12])) / os.sysconf("SC_CLK_TCK")
        return int(tail[21]) * os.sysconf("SC_PAGE_SIZE"), cpu
    report = subprocess.run(
        ["ps", "-o", "rss=", "-o", "time=", "-p", str(pid)],
        text=True,
        capture_output=True,
    )
    if report.returncode:
        raise ProcessLookupError(pid)
    rss, cpu_string = report.stdout.split()
    cpu = 0.0
    for part in cpu_string.split(":"):
        cpu = cpu * 60 + float(part)
    return int(rss) * 1024, cpu


def capture(binary, kind, size):
    lines, memory = [], []
    with subprocess.Popen(
        [str(binary), kind, size], text=True, stdout=subprocess.PIPE
    ) as child:
        def collect_stdout():
            for line in child.stdout:
                lines.append((time.monotonic_ns(), line.rstrip("\n")))

        reader = threading.Thread(target=collect_stdout)
        reader.start()
        try:
            stop = time.monotonic() + 160
            next_sample = time.monotonic()
            while reader.is_alive():
                if time.monotonic() > stop:
                    raise TimeoutError("diagnostic runner did not finish")
                before = time.monotonic_ns()
                try:
                    rss, cpu = process_sample(child.pid)
                    memory.append((before, time.monotonic_ns(), rss, cpu))
                except (ProcessLookupError, FileNotFoundError):
                    break
                # Rebase after a missed tick; don't accumulate `ps` overhead and avoid bursts.
                now = time.monotonic()
                next_sample = max(next_sample + 0.04, now + 0.01)
                time.sleep(next_sample - now)
        except BaseException:
            child.kill()
            raise
        finally:
            reader.join()
        _, status, used = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        cpu = used.ru_utime + used.ru_stime
        high_water = used.ru_maxrss * (1024 if sys.platform == "linux" else 1)
    return lines, memory, cpu, high_water, child.returncode


def p95(values):
    return sorted(values)[math.ceil(len(values) * .95) - 1] / 1_000_000


def summarize(lines, memory, total_cpu, high_water, kind, size):
    def record(prefix):
        matches = [(timestamp, line.split(",")) for timestamp, line in lines if line.startswith(prefix + ",")]
        need(len(matches) == 1, f"missing or duplicated record: {prefix}")
        return matches[0]

    need(lines and lines[-1][1] == "done", "native run did not finish")
    _, native = record("native")
    _, oracle = record("oracle")
    width, height = (1920, 1080) if size == "1080p" else (3840, 2160)
    need(native[1:3] == [str(width), str(height)], "wrong client size")
    passive = kind.startswith("passive-")
    source = "native-passive" if passive else "native"
    need(oracle[1:5] == [source, str(width), str(height), "120"], "missing expected native oracle")
    need(oracle[7] == "4a5a47d3d850b47c", "wrong source fixture")
    canvas_area = width * 3 // 4 * height
    min_change, wrap_change = map(int, oracle[5:7])
    need(min(min_change, wrap_change) * 5 >= canvas_area, "insufficient replay distinctness")
    result = {
        "host": platform.platform(),
        "kind": kind,
        "client_px": [width, height],
        "native_scale": float(native[3]),
        "refresh_millihertz": native[4],
        "monitor": ",".join(native[5:]),
        "oracle_states": 120,
        "least_changed_fraction": min_change / canvas_area,
        "wrap_changed_fraction": wrap_change / canvas_area,
        "lifetime_rss_bytes": high_water,
        "reference_qualification": "not established by this runner",
    }
    if kind == "verify":
        return result
    if kind.endswith("measure"):
        host_start, marker = record("measure")
        origin, start, end = map(int, marker[1:])
        need(start - origin == 5 * BILLION and end - start == 30 * BILLION, "wrong measurement duration")
        start_host = host_start + (start - origin)
        end_host = host_start + (end - origin)
        latency, raster, copy, present = [], [], [], []
        previous = None
        for _, line in lines:
            if not line.startswith("frame,"):
                continue
            _, id, ready, begin, raster_ns, copy_ns, submit, done = line.split(",")
            id, ready, begin, raster_ns, copy_ns, submit, done = map(int, (id, ready, begin, raster_ns, copy_ns, submit, done))
            latest = ((begin - origin + 1) * FPS - 1) // BILLION
            need(start <= ready <= begin <= submit <= done <= end, f"invalid frame times: {id}")
            need(id == latest and ready == origin + id * BILLION // FPS, f"stale frame: {id}, latest {latest}")
            need(previous is None or (id > previous and id % 120 != previous % 120), f"duplicate or reordered state: {id}")
            previous = id
            latency.append(done - ready)
            raster.append(raster_ns)
            copy.append(copy_ns)
            present.append(done - submit)
        need(latency, "no successful timed submissions")
        result.update(valid_submissions=len(latency), valid_per_second=len(latency) / 30,
                      p95_ready_to_submit_return_ms=p95(latency), p95_raster_ms=p95(raster),
                      p95_xrgb_copy_ms=p95(copy), p95_present_call_ms=p95(present))
    else:
        start_host, marker = record("idle_start")
        end_host, last = record("idle_end")
        need(int(last[2]) >= 60 * BILLION, "short idle measurement")
        earlier = [sample for sample in memory if sample[1] <= start_host]
        need(earlier, "no CPU sample before idle")
        cpu_before = earlier[-1][3]
        # Child's per-process wait4 total includes the final part of the interval. Using the
        # CPU snapshot immediately before the externally observed start is conservative.
        result.update(idle_presents=int(last[3]), idle_cpu_upper_percent=(total_cpu - cpu_before) * (100 / 60),
                      idle_duration_s=int(last[2]) / BILLION)
    used_samples = [sample for sample in memory if sample[0] <= end_host and sample[1] >= start_host]
    need(used_samples, "no process-memory samples during workload")
    stops = [min(end_host, max(start_host, sample[1])) for sample in used_samples]
    max_gap = max(b - a for a, b in zip([start_host] + stops, stops + [end_host])) / 1_000_000
    rss = max(sample[2] for sample in used_samples)
    result.update(sampled_rss_bytes=rss, sample_gap_max_ms=max_gap, sample_count=len(used_samples))
    if kind.endswith("measure"):
        latency, rate, rss_mib = (16.7, 55, 128) if size == "1080p" else (33.3, 28, 192)
        result["within_numeric_budget"] = (max_gap <= 100 and result["valid_per_second"] >= rate
                                           and result["p95_ready_to_submit_return_ms"] <= latency
                                           and max(rss, high_water) <= rss_mib * MIB)
    else:
        result["within_numeric_budget"] = (max_gap <= 100 and rss <= 64 * MIB and result["idle_presents"] == 0
                                           and result["idle_cpu_upper_percent"] <= 1)
    if passive:
        result["diagnostic_within_numeric_budget"] = result.pop("within_numeric_budget")
        result["reference_qualification"] = "passive RSS probe; deliberately excluded from Q02/Q03"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("kind", choices=["verify", "measure", "idle", "passive-measure", "passive-idle"])
    parser.add_argument("size", choices=["1080p", "4k"])
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    need(sys.platform in ("linux", "darwin"), "process sampler currently supports macOS and Linux")
    need(not args.kind.endswith("idle") or args.size == "1080p", "the idle budget uses 1080p")
    need(not args.kind.startswith("passive-") or sys.platform == "darwin", "passive probe is only qualified for this AppKit diagnostic")
    args.output.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve(strict=True)
    lines, memory, cpu, high_water, status = capture(binary, args.kind, args.size)
    (args.output / "run.csv").write_text("".join(f"{line}\n" for _, line in lines), encoding="utf-8")
    (args.output / "samples.csv").write_text(
        "before_ns,after_ns,rss_bytes,cpu_seconds\n" + "".join(",".join(map(str, sample)) + "\n" for sample in memory),
        encoding="utf-8",
    )
    need(status == 0, f"benchmark binary exited with status {status}")
    result = summarize(lines, memory, cpu, high_water, args.kind, args.size)
    result["exe_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    result["host_markers_ns"] = {line.split(",", 1)[0]: timestamp for timestamp, line in lines
                                 if line.startswith(("measure,", "idle_start,", "idle_end,", "idle_cache_reclaim,"))}
    text = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    (args.output / "summary.json").write_text(text, encoding="utf-8")
    print(text, end="")


if __name__ == "__main__":
    main()
