# Internal example probes

The root `examples/` exposes `minimal`, `quick_notes`, and `gallery`. This unpublished Cargo package holds smaller public-API recipes, standalone panel launchers, and platform diagnostics. It uses the same public API and dependency pins; it is not built by the root workspace and is excluded from the root package. The standalone panels reuse the Gallery's sources in `examples/panels/`.

From the repository root:

```sh
# Run a standalone Gallery panel.
cargo run --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --features widgets --bin desktop_calendar

# Reproduce native tests that expect a launcher and separate panel windows.
cargo run --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --features text-widgets,desktop-services,accessibility --bin gallery_windows

# Test and run the private two-window IME diagnostic.
cargo test --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --features ime-probe --bin native_ime_probe
cargo run --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --profile release-z --features ime-probe --bin native_ime_probe

# macOS only: private AppKit comparison, not the default Gallery runner.
cargo run --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --release --features macos-native-shell-experiment --bin gallery_appkit_experiment
```

Historical reports may show `cargo … --example <name>` from before the move. Keep their profile and feature flags, add `--manifest-path tools/example-probes/Cargo.toml --target-dir target`, and use `--bin <name>` instead. Probe executables now land directly in `target/<profile>/`, not under `examples/`. `s0_default` is the public `--example minimal`. Use `gallery_windows` for historical smokes that look for the original Gallery launcher or separate panel titles; the public Gallery now uses category tabs. Older one-off tools that stage a source in `examples/` also need an explicit `[[example]]` in the disposable manifest (`autoexamples = false` in the root).

See [build and verification](../../docs/BUILD.md) for the current `pan_v1`, font-size and external AppKit commands. When updating dependencies, refresh this Cargo.lock from the root lock and run `python3 -m unittest discover -s tools -p 'test_*.py'` to guard against mismatched pins.

`python3 tools/check_api_consumers.py` also stages `native_scene` and `text_editor` in isolated, locked workspaces. The tests check runner preflight rejection and Unicode editing without opening any window.
