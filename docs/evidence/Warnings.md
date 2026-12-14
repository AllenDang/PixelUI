# Strict Rust warnings matrix

Rust 1.95.0; all Clippy runs used `--locked --all-targets -- -D warnings`. The workspace runs also used `--workspace`. Release builds were checked for compiler/linker warning output separately. No lint suppression, dependency overlay, feature cut, or platform-floor change was used.

| Configuration | Platforms | Result |
|---|---|---|
| Default seed, ordinary Gallery (`text-widgets,desktop-services,accessibility`), all features | macOS arm64, macOS x86-64, Windows x86-64 MSVC, Linux x86-64 GNU | Strict Clippy clean, including library, examples and test targets. The default and Gallery release artifacts also linked without warnings on all four targets. |
| Font-off native text and individual feature paths | macOS Core Text/AppKit on both architectures; GNU/Linux Pango and native shell; system service-only, widgets-only and optional-font-only paths on supported targets | Strict Clippy clean. Linux also checked `s1-ime`, `text-edit`, `text-widgets` and `perf-tools` separately. `--all-features` alone uses cosmic-text and cannot cover the font-off native path. |
| AppKit diagnostics | macOS arm64 and x86-64 | Reconversion and AppKit Gallery linked as release binaries. `vtool` confirmed `minos 13.0` for both reconversion artifacts. Staged same-source control, AppKit, lifecycle and winit text-client consumers passed strict Clippy; none were foreground-launched for this gate. |
| Private Linux shell | Linux x86-64 GNU | Default, all features, individual XIM/text-v3/widget/transport routes, Gallery/AX/GIO/chooser/fractional routes, and the combined feature set without standalone fixtures passed strict Clippy. Widget-only locked tests: 10 passed. |
| Standalone Windows shape probe and optional font | Windows x86-64 MSVC cross-target; local isolated font crate | Strict Clippy clean. The font remains optional and outside the workspace by default. |

The widget-only Linux native shell initially failed with `E0609` because stale clipboard-action cleanup accessed a field that exists only with `desktop-services`. The cleanup now follows the field's feature gate without changing mark cancellation. The AppKit probe now uses `activate` when the selector exists and uses the documented legacy activation ABI only on macOS 13; it no longer suppresses deprecation. The pre-existing, scoped Wayland foreign-display `unsafe_code` exception is the FFI ownership boundary, not a warning workaround for this gate.

To reproduce the main lint cells (add `--target TARGET` for cross-target linting):

```sh
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --features text-widgets,desktop-services,accessibility -- -D warnings
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
# macOS, both architectures (font off)
cargo clippy --locked --workspace --all-targets --features text-widgets,desktop-services,accessibility,macos-native-shell-experiment -- -D warnings
# GNU/Linux (font off), then the formerly broken private configuration
cargo clippy --locked --workspace --all-targets --features text-widgets,desktop-services,accessibility,linux-native-shell-experiment -- -D warnings
cargo clippy --locked --manifest-path tools/linux_native_shell/Cargo.toml --all-targets --no-default-features --features shell-fixtures,widget-probe -- -D warnings
```

Logs: `target/warnings/`, including `private-linux-widget{-green,}.log`, staged probe lints and per-target release build logs. CI now lints the default, Gallery, all-feature and font-off paths; these local results do not attest hosted jobs. Windows binaries were locally cross-linked with the cached MSVC SDK; no native Windows or foreground macOS execution, performance pass, or release/package approval is claimed.
