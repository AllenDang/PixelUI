use cosmic_text::{Attrs, Family, FontSystem, fontdb::Source};
use pixelui_font_zh_hans::{FAMILY, TTF};
use std::sync::Arc;
use unicode_script::{Script, UnicodeScript};

pub(super) fn font_system() -> FontSystem {
    // fontdb shares a reference to the embedded bytes, not a 7 MiB heap copy.
    FontSystem::new_with_fonts([Source::Binary(Arc::new(TTF))])
}

pub(super) fn label_attrs<'a>(attrs: Attrs<'a>, text: &str, pixel_text: bool) -> Attrs<'a> {
    if pixel_text
        && (text.is_ascii()
            || text
                .chars()
                .any(|ch| matches!(ch.script(), Script::Latin | Script::Han)))
    {
        attrs.family(Family::Name(FAMILY))
    } else {
        attrs
    }
}
