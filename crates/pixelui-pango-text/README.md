# pixelui-pango-text

Private Rust boundary for the `linux-native-text-experiment` Cargo feature. The Rust code is statically linked into the normal Gallery executable, while Pango/PangoCairo, GLib/GObject and Cairo are **distribution runtime prerequisites of the experiment**, not bundled files. No GTK toolkit, subprocess, or GPU surface is used. The experiment has been checked with Pango 1.50 and Cairo 1.16 on GNU Linux. It is not selected by default and does not raise the current product's Linux runtime prerequisites.

The boundary keeps Pango/Cairo handles private, preserves UTF-8 byte offsets and per-run selection spans, and exposes a borrowed image tile in native-endian ARGB32. The framework decodes the color channels only for the pixels actually composited. Both platforms' native text candidates use the same UI-layer layout, editing and paint path. Neither is a standalone consumer API or a verified release profile.

See [Gallery size evidence](../../docs/evidence/Gallery-size.md) for the full configuration, container checks, and outstanding gates. This crate is unpublished.
