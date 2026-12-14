# DirectWrite and software WIC probe (development only)

This standalone workspace tests the Windows text route for the Gallery size gate. It does not depend on PixelUI and changes no production backend. DirectWrite owns temporary UTF-16 layout and hit testing. For raster, Direct2D explicitly requests a **software** render target on a WIC premultiplied BGRA bitmap; the probe creates no window or DXGI hardware surface.

From an x86-64 MSVC developer shell on Windows:

```powershell
$env:CARGO_TARGET_DIR = 'target/windows-text-probe'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release --manifest-path tools/windows_text_probe/Cargo.toml --target x86_64-pc-windows-msvc
target/windows-text-probe/x86_64-pc-windows-msvc/release/pixelui-windows-text-probe.exe
```

Default invocation requires all checks. `caret`, `bidi`, and `raster` run independently to diagnose failures: UTF-16 surrogate boundaries, disjoint mixed-direction selection, wrapped mixed-script input, premultiplied pixels, clip-invariant CPU tiles, and clearing reused bitmap memory. This does not prove every glyph is present, IME integration, native performance, or Gallery byte savings. The executable uses its own `z` profile, not the Gallery's release profile.

Cross-linking and strict Clippy passed on macOS with `cargo xwin`; Wine 11.0 is not a native validation environment. Its `HitTestTextPosition` and `HitTestTextRange` were reported as stubs (`E_NOTIMPL`), and `CreateWicBitmapRenderTarget` returned `E_FAIL`. Run the unmodified default probe on Windows 10/11 before treating any of these behaviors as verified.
