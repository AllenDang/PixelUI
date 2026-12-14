# Same-source AppKit runner comparison

Run on macOS with the repository Rust toolchain and populated Cargo cache:

```sh
bash tools/macos_appkit_runner/build.sh target/appkit-runner-arm64
bash tools/macos_appkit_runner/build.sh target/appkit-runner-intel x86_64-apple-darwin
```

Each invocation snapshots the core and builds an unpublished, isolated consumer. Both branches compile the unchanged `examples/gallery.rs` and its panel modules through the same API types and `run_desktop_windows` signature. The control reaches the ordinary window owner with Core Text enabled. The candidate consumer routes only that entry point to the existing AppKit shell, including its two-way native input and file services. The consumer is not an API or feature of the shipped `pixelui` package. It uses the ordinary `release` profile and a copied lock; registry pins, deployment target, source equality and link-map exclusions are checked. The root manifest, its lockfile, and its default backend remain unchanged.

On the host architecture, the script runs preflight tests against both routes (empty input, original invalid-size index, and binding-error precedence), strict Clippy, and external mapping checks for Gallery and a separate two-window consumer. The AppKit route checks that it cannot start off the main thread. A separate native timer fixture, not the Gallery, queries a retained NSView immediately before and after closing the first window. It verifies that the view stops exposing AX children at close, the second window survives, and the runner returns after the last close. The x86-64 command cross-links and checks the artifacts; it does not run the fixture on Intel hardware.

The timer fixture also calls the real `NSTextInputClient` range selector on a hidden, main-thread NSView. It checks screen-coordinate conversion at 2×, first-line `actualRange`, zero-width insertion geometry, a null out pointer, split-surrogate rejection, and modal/password isolation. The same check can run against portable CJK shaping: use `--features lifecycle,retained_ui/pixel-font-zh-hans` in the staged consumer when building `--example window_lifecycle`.

The hidden editor also checks the native accessibility setter. It reads the committed `AXValue`, sets a Unicode replacement through `setAccessibilityValue:`, checks one undo, and verifies that a provisional composition, a modal parent, and a password field cannot be edited through that path. Character-range AX APIs are not added by this fixture.

These probes need a macOS window server, but not foreground activation. Window mapping, native close notifications, and in-process AX/IME selector calls are not evidence for foreground accessibility, real-engine IME, file-picker interaction, Intel execution, or performance qualification.
