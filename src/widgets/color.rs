//! Typed draft state shared by palette picks, channel controls, and preview swatches.

use crate::scene::Rgba;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChannel {
    Red,
    Green,
    Blue,
    Alpha,
}

impl ColorChannel {
    pub const fn value(self, color: Rgba) -> u8 {
        match self {
            Self::Red => color.red,
            Self::Green => color.green,
            Self::Blue => color.blue,
            Self::Alpha => color.alpha,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorEdit {
    Pick(Rgba),
    SetChannel { channel: ColorChannel, value: u8 },
    Commit,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChange {
    Preview(Rgba),
    Committed(Rgba),
    Cancelled(Rgba),
}

/// A reusable straight RGBA color transaction; no hidden color-space conversion.
pub struct ColorDraft {
    committed: Rgba,
    current: Rgba,
}

impl ColorDraft {
    pub const fn new(color: Rgba) -> Self {
        Self {
            committed: color,
            current: color,
        }
    }

    pub(super) const fn current(&self) -> Rgba {
        self.current
    }

    pub(super) const fn committed(&self) -> Rgba {
        self.committed
    }

    pub fn apply(&mut self, edit: ColorEdit) -> ColorChange {
        match edit {
            ColorEdit::Pick(color) => self.current = color,
            ColorEdit::SetChannel { channel, value } => {
                *match channel {
                    ColorChannel::Red => &mut self.current.red,
                    ColorChannel::Green => &mut self.current.green,
                    ColorChannel::Blue => &mut self.current.blue,
                    ColorChannel::Alpha => &mut self.current.alpha,
                } = value;
            }
            ColorEdit::Commit => {
                self.committed = self.current;
                return ColorChange::Committed(self.current);
            }
            ColorEdit::Cancel => {
                self.current = self.committed;
                return ColorChange::Cancelled(self.current);
            }
        }
        ColorChange::Preview(self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_cancellation_restores_latest_commit_and_never_commits_preview() {
        let first = Rgba {
            red: 180,
            green: 105,
            blue: 20,
            alpha: 255,
        };
        let mut color = ColorDraft::new(first);
        let second = Rgba { alpha: 0, ..first };
        assert_eq!(
            color.apply(ColorEdit::SetChannel {
                channel: ColorChannel::Alpha,
                value: 0
            }),
            ColorChange::Preview(second)
        );
        assert_eq!(
            color.apply(ColorEdit::Cancel),
            ColorChange::Cancelled(first)
        );
        assert_eq!(
            color.apply(ColorEdit::Pick(second)),
            ColorChange::Preview(second)
        );
        assert_eq!(
            color.apply(ColorEdit::Commit),
            ColorChange::Committed(second)
        );
        assert_eq!(
            color.apply(ColorEdit::Pick(first)),
            ColorChange::Preview(first)
        );
        assert_eq!(
            color.apply(ColorEdit::Cancel),
            ColorChange::Cancelled(second)
        );
        assert_eq!(ColorChannel::Alpha.value(second), 0);
    }
}
