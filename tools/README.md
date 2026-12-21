# Developer tools

These tools are for the repository checkout, not the published crate or its runtime.

| When you need to… | Start here |
|---|---|
| Change the public API or GBNF | `gbnf_public_api.py`, `pixelui_grammar.py`, and `check_api_grammar.py`. `fixtures/gbnf/` contains inputs for those checks and the Python regression suite, not captured results. |
| Check that external apps can use the API | `check_api_consumers.py` and `api-consumers/`; use `check_headless_probes.py` and [`example-probes/`](example-probes/README.md) for focused behavior checks. |
| Reproduce native IME, accessibility, clipboard, or window issues | [`linux_native_shell/`](linux_native_shell/README.md), [`linux_gnome_ibus/`](linux_gnome_ibus/README.md), [`macos_appkit_runner/`](macos_appkit_runner/README.md), [`macos_winit_text_client/`](macos_winit_text_client/README.md), and [`windows_text_probe/`](windows_text_probe/README.md). Platform smoke scripts and `appkit_*.swift.txt` sources can also be run manually; CI does not cover all native scenarios. |
| Compare builds or diagnose a performance regression | `seed_release.py`, `runtime_sizes.py`, and `pan_v1.py`. These create local results under `target/`. |
| Compare macOS physical footprint with a sibling CPUI checkout | [`footprint_probe.py`](../docs/BUILD.md#compare-macos-physical-footprint). Runs matched visible release fixtures for blank idle, text idle, and text redrawing. |

See the [build guide](../docs/BUILD.md) and [CI workflow](../.github/workflows/verification.yml) for commands. Keep reproducible inputs in Git; put captures, timing results, logs, and generated binaries under `target/`, not here.
