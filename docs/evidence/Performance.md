# Q01–Q03: pan-v1 diagnostics

## Pinned fixture and validation

`pan-v1` is the `perf-tools` diagnostic, never an option on a shipped demo. The asymmetric, deterministic 256×256 RGBA8 source includes transparent, translucent and opaque texels. Dump it with `pan_v1 fixture PATH`; SHA-256 `fbe2c93a32657818d06d5543abb733da0cbf52855c594bbbecbb3e9c68e99447`, plus a runtime-checked 64-bit word fingerprint `4a5a47d3d850b47c`. At each specified physical client size there is one canvas and exactly 100 visible non-canvas widgets, including 20 fixed mixed-script labels and an active system-shaped editor. The canvas occupies the left 3/4, uses an opaque 8px checker, 16× nearest zoom, and offsets `(64+4n, 64+2n)` for `n=0..119`.

The driver routes a normalized captured drag through `Panel::apply_input`, the real scene/layout, and the normal widget renderer. The native run compares every pixel in the canvas against a separate scalar renderer before the successful native submission. Both the offscreen 1080p/4K runs and native 1080p have **120 unique states**. Least difference between adjacent states: **33.74%** at 1080p and **33.79%** at 4K; wrap difference **98.72%** / **98.37%**. Layout is checked against the physical client; a resize negotiation cannot silently substitute a smaller client. A 4K native attempt was rejected because the current 3440×1440 monitor could not show the full client. Offscreen correctness is not native 4K evidence.

The resident CPU frame now repaints only scene damage; a fresh native buffer with age 0 still receives a full copy. Color composition over both checker colors is reused across runs of each source texel and prepared rows are reused vertically (no extra frame allocation). Graphics/pixel behavior rechecked against the oracle at both sizes and clipped scalar tests. macOS arm64 **72 core + 8 S1 tests** and strict Clippy, Linux x86-64 container **74 library tests**, Windows x86-64 cross-typecheck.

## Local AppKit runs — not Q02 certification

Apple M1 Max / 32 GiB, macOS 26.6.2 (`25G83`), Dell P3421W at 3440×1440/60 Hz, scale 1, physical client **1920×1080**. `winit 0.30.13`, `softbuffer 0.4.8`, Rust 1.95.0, system text, desktop services and accessibility included. No reference Mac mini or certified Linux/Windows session was available here. The separate Rust diagnostic has no app-side GPU renderer; AppKit submits through the OS compositor.

Absolute 60 Hz ready deadlines, latest ready ID at frame start, 5 s warm-up and 30 s measurement. Ordinary redraw dispatch, no verify pass or frame logging within the timed raster loop; CSV frame records are emitted afterward. Each row below is one successful run. A second `release-z` attempt was discarded when the window lost focus or became obscured; do not infer three repetitions.

| Profile | Valid submissions | Valid/s | P95 ready→present return | P95 raster / copy / present | Peak RSS* |
|---|---:|---:|---:|---:|---:|
| `release` | 1,800 | 60.0 | 9.366 ms | 0.889 / 1.819 / 5.844 ms | 129.14 MiB |
| `release-s` | 1,800 | 60.0 | 9.006 ms | 0.931 / 1.440 / 5.798 ms | 129.12 MiB |
| `release-z` | 1,800 | 60.0 | 9.534 ms | 1.452 / 1.433 / 5.816 ms | 128.91 MiB |

\* Stricter of sampled process RSS and lifetime RSS high-water (`wait4`, each run includes verification). Maximum gaps across these samples: 63.3, 63.2 and 84.3 ms. These are successful submit returns, **not** compositor frame rate or input-to-photon latency. Earlier `release-z` diagnostics were 29.39 ms (before cache and scheduling changes) and 21.65 ms (before the checker fast path).

`release-z` idle: 5 s static warm-up, **60.001 s** interval, **0** present calls; conservative CPU upper estimate **0.0241%** of a single core, sampled peak **120.72 MiB RSS**, 89.0 ms largest sample gap. `vmmap` on a separate diagnostic showed a smaller physical footprint (~61 MiB); that is a different metric and is **not** substituted for RSS. The local measurements clear the 1080p time/rate and idle CPU targets but **miss both RSS limits** (128 MiB timed, 64 MiB idle). No profile is accepted for release. Keep Q02/Q03 open for qualified hardware, 4K native timing, three valid repeats, and the measured memory budget failures.

## Q01 local package comparison

Stripped public `text_editing` demo with `text-widgets,desktop-services,accessibility`; optional column adds `pixel-font-zh-hans`. Compare the same demo on each `opt-level`, including the OFL notices in font-enabled packages. No benchmark code, replay flags, or font in the system-only runtime. macOS arm64 evidence only:

| Profile | System executable & uncompressed | System ZIP | Fusion executable | Fusion uncompressed | Fusion ZIP |
|---|---:|---:|---:|---:|---:|
| `release` | 2,532,064 | 1,199,007 | 9,896,416 | 9,914,970 | 2,948,155 |
| `release-s` | 2,053,728 | 976,274 | 9,418,096 | 9,436,650 | 2,725,499 |
| `release-z` | 1,762,160 | 935,281 | 9,126,528 | 9,145,082 | 2,683,868 |

All six local packages fall below the 12 MiB stripped and 20 MiB uncompressed thresholds. Imports were OS frameworks/libraries only with `minos 13.0`. Both `release-z` variants mapped a real AppKit window when launched after unpacking. These comparison ZIPs omit final release documentation/inventory and do not attest all supported OS floors. The smallest is not automatically the release choice. Per-run summaries and package hashes: [pan-v1-macos-arm64.json](pan-v1-macos-arm64.json); raw frame logs, sampling, feature trees, imports and ZIPs are generated under `target/pan-v1/` and `target/q01/`.

## macOS raster memory follow-up

The table above is the pre-reclamation baseline. `vmmap -summary` during a separate 1080p idle investigation showed about 15.8 MiB of live large allocations, another 15.9 MiB of empty large allocator regions, and about 8.2 MiB in CoreAnimation. The small `desktop_services` process itself sampled at 87,200 KiB RSS (20.8 MiB physical footprint) in the same OS session. These diagnostics distinguish metrics and possible contributors; they are not proof that all shared residency is irreducible.

Large backing buffers are no longer retained when a window shrinks substantially. On AppKit, a 4 MiB-or-larger CPU raster is now released once after three seconds with no submits. The same operation drops rasterized glyphs but retains font matching, editor layout and the presented AppKit image. It does not submit or request a redraw; the next normal redraw allocates and fully rebuilds the CPU frame. macOS **74 core + 8 S1 tests**, strict Clippy, unclipped/clipped oracle at both sizes, Linux x86-64 container **75 library tests**, Windows x86-64 cross-typecheck. Unit tests check timer behavior, actual capacity release, and exact reconstruction. Real post-change process RSS and cold-frame latency still need measurement; the OS allocator may keep freed virtual/physical pages. Neither timeout nor measurement metric is treated as a budget pass.

The next AppKit experiment paints premultiplied RGBA directly into a fresh native `u32` buffer, then converts that same storage to XRGB. No unsafe slice casting and no second full-size CPU frame. Platforms with aged buffers keep the incremental path. The platform-independent byte-equivalence test covers translucent composition, clipped blits and row padding. The separate passive-window probes (`passive-measure` / `passive-idle`) verified all 120 states without making the diagnostic the foreground application. Measured **115.02 MiB** lifetime RSS active and **107.09 MiB** sampled RSS idle; passive active P95 **20.394 ms**, idle **0** presents. This identifies a memory/latency tradeoff; loss of focus invalidated the attempted foreground re-run, so the passive probes cannot certify Q03. Active/idle budgets still require a valid foreground run and idle RSS remains over its target.

The final version of this optimization retains one unchanged region (at most 2 MiB) while drawing the rest directly into the native buffer. The cache is invalidated by intersecting damage, viewport or scale changes, and freed in the one-shot idle reclaim. In real foreground AppKit with `--release`, 1080p/scale 1/60 Hz and the same fixture, all 120 native pixel checks passed. The 30 s run had **1,800** valid submits, **9.736 ms** P95 and **117.16 MiB** peak process RSS (baseline `--release`: 129.14 MiB). In a separate 60 s idle run with zero presents, RSS was **116.80 MiB**, sampled at a maximum gap of **68.17 ms**; CPU was at most **0.0175%** of one core. The diagnostic released **2,096,640 bytes** of Rust-owned cache. Old idle baseline (`release-z`) was 120.72 MiB, so the idle comparison also varies by profile; **64 MiB remains unmet**. The idle test with a 125 ms sample gap was discarded and rerun with absolute 40 ms sampling. macOS **77 core + 8 S1 tests**, Linux x86-64 container **78 library tests**, Windows x86-64 typecheck and strict Clippy passed. The reduction is verified locally, not a replacement for the Q02 matrix or a Q03 pass.

A same-profile foreground `release-z` idle repeat measured **108.45 MiB** sampled RSS (old `release-z`: **120.72 MiB**), **0** presents, 60.001 s at maximum sample gap **74.34 ms**, and at most **0.0034%** CPU. All 120 native frames again matched the oracle; one idle reclaim freed **2,096,640 bytes**. Logs: `target/pan-v1/direct-cache-release-{active,idle-retry}` and `target/pan-v1/direct-cache-release-z-idle`. The unchanged 64 MiB idle limit and all reference acceptance are still open.

## Gallery release inventory

The `widget_controls` subset measurements are not complete Gallery or package measurements. Use the complete C01 Gallery for release inventory when it is shipped. Keep the optional `pixel-font-zh-hans` asset separate in reports; Q01 still applies, with no additional Gallery-only size gate.

Full Gallery checkpoint, macOS arm64, Rust 1.95.0, `release` (`opt-level = 3`) only:

| Font | Stripped executable (bytes) | Uncompressed runtime (bytes) | Comparison ZIP (bytes) |
|---|---:|---:|---:|
| System | 2,697,520 | 2,697,520 | 1,293,026 |
| Optional Fusion Pixel | 10,061,872 | 10,080,426 | 3,040,260 |

Both rows fall below the Q01 byte limits. These are local comparison archives from the round-1 checkpoint (`target/q01/gallery/sizes.json`), not normalized release packages. They do not verify Gallery `s`/`z`, other platforms, licenses, or installation on clean systems.

The withdrawn Q01G (1 MB Gallery-only target), its backend comparisons, and the old S0/S2 diagnostic reports are archived in Git, not maintained test instructions: `git show 4abd284:docs/evidence/Gallery-size.md` (or substitute `S0.md` / `S2.md`). Use [the current build and test instructions](../BUILD.md) for Q01–Q03 and the native acceptance matrix. Historical results do not qualify the current release.
