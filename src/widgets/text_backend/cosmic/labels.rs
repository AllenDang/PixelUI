//! Retain short, plain pixel-label layouts across damage paints.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
};

use cosmic_text::{
    Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, FontSystem, Metrics, Shaping, Wrap,
};

use super::alignment;
use crate::{
    scene::RectPx,
    widgets::{LabelLayout, LabelOverflow},
};

const ENTRIES: usize = 192;
const TEXT_BYTES: usize = 96;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Spec {
    font: f32,
    width: Option<u32>,
    wrap_height: Option<u32>,
    layout: LabelLayout,
}

impl Spec {
    pub(super) fn new(size: f32, area: RectPx, layout: LabelLayout) -> Self {
        Self {
            font: size.clamp(1., 512.),
            width: (layout != LabelLayout::default()).then(|| area.left.abs_diff(area.right)),
            wrap_height: (layout.overflow == LabelOverflow::Wrap)
                .then(|| area.top.abs_diff(area.bottom)),
            layout,
        }
    }

    fn metrics(self) -> Metrics {
        Metrics::new(self.font, self.font * 1.22)
    }

    pub(super) fn offset_y(self, area: RectPx) -> i32 {
        if self.wrap_height.is_some() {
            0
        } else {
            (area
                .top
                .abs_diff(area.bottom)
                .saturating_sub(self.metrics().line_height.ceil() as u32)
                / 2) as i32
        }
    }

    pub(super) fn shape(
        self,
        label: &mut Buffer,
        fonts: &mut FontSystem,
        text: &str,
        attrs: &Attrs<'_>,
    ) {
        let mut buffer = label.borrow_with(fonts);
        buffer.set_metrics_and_size(
            self.metrics(),
            self.width.map(|w| w as f32),
            self.wrap_height.map(|h| h as f32),
        );
        buffer.set_wrap(if self.wrap_height.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_ellipsize(if self.layout.overflow == LabelOverflow::Ellipsis {
            Ellipsize::End(EllipsizeHeightLimit::Lines(1))
        } else {
            Ellipsize::None
        });
        buffer.set_text(
            text,
            attrs,
            Shaping::Advanced,
            self.width.map(|_| alignment(self.layout.align)),
        );
        buffer.shape_until_scroll(false);
    }

    fn hash(self, text: &str) -> u64 {
        let mut hash = DefaultHasher::new();
        (
            text,
            self.font.to_bits(),
            self.width,
            self.wrap_height,
            self.layout.align as u8,
            self.layout.overflow as u8,
        )
            .hash(&mut hash);
        hash.finish()
    }
}

struct Entry {
    spec: Spec,
    text: Box<str>,
    buffer: Buffer,
}

#[derive(Default)]
pub(super) struct LayoutCache {
    entries: HashMap<u64, Entry>,
    fifo: VecDeque<u64>,
    #[cfg(test)]
    last: Option<u64>,
}

impl LayoutCache {
    pub(super) fn get(
        &mut self,
        fonts: &mut FontSystem,
        text: &str,
        spec: Spec,
    ) -> Option<&Buffer> {
        // Long or wrapped content can retain substantially more shaping state.
        // Keep the cache focused on short UI labels (and tightly bound its input).
        if text.len() > TEXT_BYTES
            || spec.wrap_height.is_some()
            || !spec.font.is_finite()
            || text.bytes().any(|b| matches!(b, b'\n' | b'\r'))
        {
            return None;
        }
        let key = spec.hash(text);
        if !self
            .entries
            .get(&key)
            .is_some_and(|e| e.spec == spec && *e.text == *text)
        {
            let mut buffer = Buffer::new_empty(spec.metrics());
            spec.shape(&mut buffer, fonts, text, &Attrs::new());
            if !self.entries.contains_key(&key) {
                if self.entries.len() >= ENTRIES {
                    let oldest = self.fifo.pop_front().expect("nonempty layout cache");
                    self.entries.remove(&oldest);
                }
                self.fifo.push_back(key);
            }
            // Always check exact text and metrics; a hash collision is only an eviction.
            self.entries.insert(
                key,
                Entry {
                    buffer,
                    spec,
                    text: text.into(),
                },
            );
        }
        #[cfg(test)]
        {
            self.last = Some(key);
        }
        Some(&self.entries[&key].buffer)
    }

    #[cfg(test)]
    pub(super) fn last(&self) -> Option<&Buffer> {
        self.entries.get(&self.last?).map(|entry| &entry.buffer)
    }
}
