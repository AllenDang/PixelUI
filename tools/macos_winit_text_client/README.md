# Hidden winit text-client fixture

On macOS, using the project's toolchain and a locally cached copy of the pinned crates:

```sh
bash tools/macos_winit_text_client/run.sh target/winit-text-client
```

The fixture opens two hidden native winit windows. It calls the first window's real `NSTextInputClient` selectors, checks a UTF-16 marked range containing a surrogate pair and a nonempty candidate rectangle, then commits an attributed Unicode string. Only the original window may receive the exact enabled, UTF-8 preedit, clear and commit sequence.

An optional second argument selects a local, staged copy of winit **0.30.13** for comparison. The script writes a separate unpublished consumer and lockfile to the output directory; it never changes the root manifest or lockfile. This tests native selector ABI and winit event delivery. It does not drive a foreground IME, verify reconversion, or qualify a default backend.
