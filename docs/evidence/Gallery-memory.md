# Gallery memory attribution — macOS arm64

## Finding

A large passive Gallery window reproduced the reported scale: **168.7 MiB lifetime peak RSS** (176.9 MB decimal), then **150.9 MiB sampled steady RSS**. The actual drawable was **3362×1378 pixels**, not the requested 3840×2160. The default **826×475** at 1× was **85.7–86.0 MiB steady RSS**, so the observed large-window result is not the startup cost of the default Gallery. The dimensions, scale, workload and RSS command of the original observation were not supplied; this is a matching-scale reproduction, not identification of that original process.

## Measurements

MacBookPro18,2/M1 Max, macOS 26.6.2 (25G83), Rust 1.95.0, current working checkout; winit 0.30.13 and softbuffer 0.4.8 with the ordinary Gallery's widgets, system fonts, desktop services and accessibility. The unmodified ordinary release compiled with locked dependencies. Native attribution used a disposable copy of the checkout with passive window activation, diagnostics and controls; the stricter second copy shows the window after installing AccessKit via AppKit `orderFront:` and ignores pointer hits, and has symbols for attribution. Its AppKit text-client bindings support the passive probe; the ordinary window runner and CPU presentation path still run. No changes to shipped Rust or dependency pins. One run from the first harness that unexpectedly became frontmost was stopped and excluded. Valid observations kept a different frontmost PID and saw the target window on screen, the actual physical extent and two successful age-zero submits.

RSS and physical footprint were sampled every 50 ms with `proc_pid_rusage` (steady = median of final 2 s; runs lasted 6–8 s). Peak RSS is Darwin `wait4.ru_maxrss`, which catches transients the samples can miss. `vmmap`, `footprint`, `heap` and a separate stack-logging run identify actual region types and live allocations. Stack-logging overhead is excluded from ordinary measurements. Values below are MiB. A macOS footprint is not RSS; `vmmap TOTAL RESIDENT` across shared-cache region mappings must not be added up and substituted for process RSS.

| Window / control | Actual physical client | Steady RSS | Steady footprint | Lifetime peak RSS |
|---|---:|---:|---:|---:|
| Gallery, ordinary release features, default 1×, two runs | 826×475 | 85.67–86.02 | 22.49–22.66 | 87.34–87.39 |
| Scene-only blank window, same-sized, same linked probe | 826×475 | 83.14 | 21.44 | 84.73 |
| Gallery, debug, vs 86.08 RSS / 22.86 footprint from matching guarded release | 826×475 | 90.95 | 22.94 | 92.47 |
| Gallery, default logical window at Retina 2× | 1652×950 | 104.09 | 40.99 | 110.19 |
| Gallery, 1080p | 1920×1080 | 111.64 | 48.42 | 119.70 |
| Gallery, large 1×, no inspector attached | 3362×1378 | 150.94 | 87.81 | 168.69 |
| Gallery, large 2× | 3456×2104 | 191.39 | 128.34 | 219.27 |

## Where the memory goes

For the 3362×1378 inspector run, one `width × height × 4` buffer is 18,531,344 bytes (**17.67 MiB**). `vmmap` reported these separate dirty regions:

| Owner / state | Resident MiB | Interpretation |
|---|---:|---|
| `MALLOC_LARGE (empty)` | **35.4** | Two freed, still-resident large allocator regions, each about one frame. These are not live buffers owned by the Gallery. |
| Live `MALLOC_LARGE` | **17.7** | One full drawable in `Panel::present`'s stack. The pinned softbuffer CoreGraphics backend allocates `vec![0; width * height]` on each acquisition and hands the storage to a `CGDataProvider` on submit; its release callback owns the drop. |
| CoreAnimation | **17.8** | A frame-sized native backing allocation. Counted separately from the current softbuffer pixels. |
| Other physical footprint | **~16.6** | Allocator small regions, dirty runtime/framework data, page tables and other state. |

Those first three rows account for about **71 of 87.5 MiB of footprint** in that run. Steady RSS was 150.73 MiB. The ~63 MiB difference is an accounting difference, not another Rust heap bucket; read-only/shared mappings and clean files are visible in the process, and the blank native control already has substantial RSS. At 1080p, the empty large regions total 15.8 MiB and the live image plus CoreAnimation backing is about 15.9 MiB. At 3456×2104, the empty regions are 55.5 MiB and the two live frame-sized regions are 27.8 MiB each. The size dependence separates the dominant window storage from app contents.

The linked-but-unused program used 8.27 MiB RSS / 1.63 MiB footprint. Constructing all retained Gallery pages without opening a window took 10.89 / 3.86 MiB, an increment of **2.62 / 2.23 MiB**. At default size the native application had about **8.3 MiB live malloc**, vs **5.85 MiB** for the same-sized blank native control. The allocator zones had ~15.8 MiB resident, not 15.8 MiB of live Rust objects. One Text-page startup was comparable to the Controls startup at 1×; this does not bound shaping after all languages, editors and DPI changes. The optional pixel font was off. These observations do not support cutting widgets, fonts, IME or AX as the first memory fix.

The ordinary macOS branch already draws straight into fresh native words when age is zero and releases local raster storage after 3 s for large windows ([present path](../../src/desktop/presentation.rs)). Its optional unchanged-region cache is [limited to 2 MiB](../../src/desktop/direct_cache.rs), and `mem_reclaimed` fired in the large runs. This reclaim cannot drop the image that the CALayer is displaying or force libmalloc to return freed pages.

## Causal check and options

In a **process-only** matched A/B, starting the same diagnostic binary with `MallocLargeCache=0` removed both `MALLOC_LARGE (empty)` regions; it did not remove the current image or its CoreAnimation backing. Treat this as a diagnostic switch, not a supported product setting or a global environment change.

| Physical client | Steady RSS, default → cache off | Steady footprint, default → cache off | Peak RSS, default → cache off |
|---|---:|---:|---:|
| 1920×1080 | 111.64 → 95.64 | 48.42 → 31.52 | 119.70 → 119.48 |
| 3362×1378 | 150.73 → 115.20 | 87.53 → 51.22 | 168.59 → 168.55 |
| 3456×2104 | 191.39 → 135.48 | 128.34 → 71.47 | 219.27 → 218.88 |

The 3362×1378 pair without `vmmap`/`heap` attachment repeated the result (150.94 → 115.42 steady RSS; 168.69 → 168.56 peak). A separate diagnostic call to `malloc_zone_pressure_relief(NULL, 0)` after local raster reclaim returned **0** at both tested extents; at 3362×1378 the empty blocks remained and steady RSS stayed 150.8 MiB. Do not add that idle call as a fix.

1. **First implementation experiment: reclaim only native frame allocations.** Keep the ordinary backend and current ownership contract. Test an upstreamable macOS large-buffer backing strategy that makes retired pages return promptly (e.g. explicit VM-backed storage for large slabs), or a narrowly bounded per-window reuse pool with an actual eviction/release policy. CoreGraphics must own the data until the provider release callback; never reuse a buffer while AppKit can still read it. A pool alone does not guarantee smaller idle RSS. Aim for the measured **16–56 MiB steady reduction** at these sizes, not a global allocator policy. Check close, hide, repeated resize and monitor scale transitions; verify present failures still leave damage pending.
2. **Peak is a separate problem.** Avoid redundant initial full-frame submits only after tracing their causes and distinguishing real expose/DPI/update events. Measure simultaneous old/new CoreGraphics backing and the CoreAnimation copy/convert path before proposing a deeper presenter change. At 3362×1378, one fewer *concurrent* full drawable would save about 17.7 MiB if it really disappears; that is a budget hypothesis, not an A/B result. Keep age-zero expose repair, damage confirmation and pixel equivalence.
3. **Defer eager Gallery/page and text-cache tuning.** Lazy first-mount may recover a couple of MiB, with a first-tab latency and identity/focus tradeoff. Profile actual multi-page/CJK editing traces before tightening font or glyph caches. Do not cut accessibility or replace the default shaper to chase this result.
4. **Immediate usage option:** keep a smaller window if large idle RSS matters. At equal logical size 2× demands four times the backing pixels. This is not a request to reduce raster quality or cap DPI in the library.

A production change should compare identical physical extents/profiles, report steady RSS, lifetime high-water and footprint separately, check the existing pixel oracle and subsequent repaint after idle, and verify frame pacing and native AX/IME/resize. This passive startup attribution is not Q03 acceptance, not a 60 s idle run, and not an assertion about Windows or Linux.

Raw logs, byte-level CSVs, disposable source and sample harness: `target/gallery-memory/`. The second harness can replay a pair with `python3 target/gallery-memory/sample.py <label> --binary gallery-passive2 --size 3840x2160 --inspect`, then run the same command with `MallocLargeCache=0` and a new label. Compare `mem_extent` (the OS can clamp or choose a different display) and use `guarded-clamped*/summary.json`, `vmmap-summary.log`, and `guarded-clamped-stacks/malloc-history.log.gz` for the attributed observations.
