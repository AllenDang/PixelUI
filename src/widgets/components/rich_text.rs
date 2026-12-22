//! A retained paragraph of styled display text. Runs wrap together; this
//! component does not parse markup, handle links, or support text selection.

use std::ops::Range;

use cosmic_text::{Attrs, Color, Family, Style, Weight};

use crate::scene::{NodeId, PointPx, RectPx, Rgba, Scene};
use crate::widgets::{
    CustomAccessibility, CustomPaint, CustomRole, CustomWidget, LabelAlign, MAX_LABEL_BYTES,
    WidgetError, Widgets, custom::check_static_text,
};

/// Text and styling for one inline run. Style methods can be combined.
#[derive(Clone, Debug)]
pub struct TextRun {
    text: String,
    style: RunStyle,
}

impl TextRun {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: RunStyle::default(),
        }
    }

    #[must_use]
    pub fn bold(mut self) -> Self {
        self.style.bold = true;
        self
    }

    #[must_use]
    pub fn italic(mut self) -> Self {
        self.style.italic = true;
        self
    }

    /// Use a monospace font, without adding padding or a background.
    #[must_use]
    pub fn code(mut self) -> Self {
        self.style.monospace = true;
        self
    }

    /// Override the theme's text color for this run.
    /// An indivisible glyph uses the ink of the first character in its shaping
    /// cluster, even if that cluster includes characters from multiple runs.
    #[must_use]
    pub fn color(mut self, ink: Rgba) -> Self {
        self.style.ink = Some(ink);
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RunStyle {
    bold: bool,
    italic: bool,
    monospace: bool,
    ink: Option<Rgba>,
}

impl RunStyle {
    fn attrs(self) -> Attrs<'static> {
        let mut attrs = Attrs::new();
        if self.bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if self.italic {
            attrs = attrs.style(Style::Italic);
        }
        if self.monospace {
            attrs = attrs.family(Family::Monospace);
        }
        if let Some(ink) = self.ink {
            attrs = attrs.color(Color::rgba(ink.red, ink.green, ink.blue, ink.alpha));
        }
        attrs
    }
}

/// A read-only paragraph bound to a non-focusable scene node.
///
/// Text wraps to the node's width, with no built-in padding. The node's height
/// clips overflow; allocate it in the scene like any other display element.
/// All runs use the theme's UI font size but always use shaped lettering,
/// regardless of the theme's pixel-text setting.
#[derive(Clone, Debug)]
pub struct RichText {
    text: String,
    runs: Vec<(Range<usize>, RunStyle)>,
    align: LabelAlign,
}

impl RichText {
    /// Runs concatenate exactly: include spaces where needed. LF and tab are
    /// allowed; other control characters and text over [`MAX_LABEL_BYTES`]
    /// are rejected with [`WidgetError::InvalidLabel`].
    pub fn new(runs: impl IntoIterator<Item = TextRun>) -> Result<Self, WidgetError> {
        let mut paragraph = Self {
            text: String::new(),
            runs: Vec::new(),
            align: LabelAlign::Left,
        };
        for TextRun { text, style } in runs {
            if text.is_empty() {
                continue;
            }
            let start = paragraph.text.len();
            if text.len() > MAX_LABEL_BYTES - start {
                return Err(WidgetError::InvalidLabel);
            }
            check_static_text(&text)?;
            paragraph.text.push_str(&text);
            let end = paragraph.text.len();
            if let Some((range, last_style)) = paragraph.runs.last_mut()
                && *last_style == style
            {
                range.end = end;
            } else {
                paragraph.runs.push((start..end, style));
            }
        }
        Ok(paragraph)
    }

    /// Align wrapped lines horizontally. The paragraph starts at the top.
    #[must_use]
    pub fn align(mut self, align: LabelAlign) -> Self {
        self.align = align;
        self
    }

    /// The full, unstyled paragraph, including text clipped from view.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Bind to an existing scene node. To replace a mounted paragraph, use
    /// [`Widgets::edit_custom`] with the new `RichText`.
    pub fn bind(
        self,
        widgets: &mut Widgets,
        scene: &mut Scene,
        node: NodeId,
    ) -> Result<(), WidgetError> {
        widgets.bind_custom(scene, node, self)
    }
}

impl CustomWidget for RichText {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        if self.text.is_empty() {
            return;
        }
        let size = f32::from(paint.theme.font_size) * paint.scale() as f32;
        let (bounds, clip, ink) = (paint.bounds(), paint.clip(), paint.theme.text);
        let spans = self
            .runs
            .iter()
            .map(|(range, style)| (&self.text[range.clone()], style.attrs()));
        let dot = paint
            .theme
            .pixel_text
            .then(|| crate::widgets::text_backend::pixel_dot(paint.scale()));
        paint.text.backend.draw_rich_text(
            paint.canvas,
            &self.text,
            spans,
            bounds,
            clip,
            (size, ink, self.align, dot),
        );
    }

    fn hit_test(&self, _: PointPx, _: RectPx, _: f64) -> bool {
        false
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: self.text(),
            role: CustomRole::Label,
        })
    }
}

#[cfg(test)]
mod tests;
