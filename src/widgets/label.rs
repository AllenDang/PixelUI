//! Presentation options for a retained label. The accessible text is never truncated.

use super::{Image, Theme, Widget, WidgetError, Widgets};
use crate::scene::{NodeId, RectPx, Scene};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelOverflow {
    #[default]
    Clip,
    Ellipsis,
    Wrap,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabelLayout {
    pub align: LabelAlign,
    pub overflow: LabelOverflow,
}

/// A decorative image, scaled to fit a square of `side` logical pixels.
pub struct LabelIcon {
    pub image: Image,
    pub side: u16,
}

#[derive(Default)]
pub struct LabelFormat {
    pub layout: LabelLayout,
    pub icon: Option<LabelIcon>,
}

/// Semantic text roles. All sizes are relative to the theme's UI size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextRole {
    /// Use the theme unchanged, including its pixel-lettering preference.
    #[default]
    Ui,
    /// A section title, slightly larger in a non-pixel theme.
    Heading,
    /// Content, including multilingual rows and editors.
    Body,
    /// Secondary text at the normal UI size, in the theme's muted color.
    Hint,
}

impl Widgets {
    /// Set a bound widget's text role without changing its label, accessibility
    /// name, or layout. Size the widget to suit the new role.
    /// Widgets that draw no text reject non-default roles with `NotLabeled`.
    pub fn set_text_role(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        role: TextRole,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() || !self.by_node.contains_key(&node) {
            return Err(WidgetError::UnknownNode { node });
        }
        if role != TextRole::Ui
            && matches!(
                self.by_node.get(&node),
                Some(
                    Widget::Image(_)
                        | Widget::Overlay(_)
                        | Widget::Separator
                        | Widget::Splitter(_)
                        | Widget::ScrollArea(_)
                        | Widget::PixelCanvas(_)
                )
            )
        {
            return Err(WidgetError::NotLabeled { node });
        }
        if self.text_roles.get(&node).copied().unwrap_or_default() != role {
            if role == TextRole::Ui {
                self.text_roles.remove(&node);
            } else {
                self.text_roles.insert(node, role);
            }
            scene.invalidate_content(node);
        }
        Ok(())
    }

    pub(crate) fn text_theme(&self, node: NodeId) -> Theme {
        let mut theme = self.theme;
        let Some(&role) = self.text_roles.get(&node) else {
            return theme;
        };
        let pixel_labels = theme.pixel_text;
        #[cfg(feature = "text-widgets")]
        let pixel_labels =
            pixel_labels && !matches!(self.by_node.get(&node), Some(Widget::TextField(_)));
        match role {
            TextRole::Heading | TextRole::Body if !pixel_labels => {
                theme.font_size = (theme.font_size + 2).min(256);
            }
            TextRole::Hint => {
                theme.text = theme.muted_text;
            }
            _ => {}
        }
        theme
    }

    /// Sets presentation on a bound `Widget::Label`. Pass the default to reset it.
    pub fn format_label(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        format: LabelFormat,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        if !matches!(self.by_node.get(&node), Some(Widget::Label { .. })) {
            return Err(WidgetError::NotLabeled { node });
        }
        if format.icon.as_ref().is_some_and(|icon| icon.side == 0) {
            return Err(WidgetError::InvalidImage);
        }
        if format.layout == LabelLayout::default() && format.icon.is_none() {
            if self.label_formats.remove(&node).is_none() {
                return Ok(());
            }
        } else {
            self.label_formats.insert(node, format);
        }
        scene.invalidate_content(node);
        Ok(())
    }
}

impl LabelIcon {
    pub(super) fn place(&self, area: RectPx, scale: f64) -> Option<(RectPx, i32)> {
        area.intersect(area)?;
        let max = ((f64::from(self.side) * scale).round() as i32).max(1);
        let side = u64::from(
            area.right
                .abs_diff(area.left)
                .min(area.bottom.abs_diff(area.top))
                .min(max as u32),
        );
        let extent = self.image.extent;
        let source = u64::from(extent.width.max(extent.height));
        let width = (u64::from(extent.width) * side / source).max(1) as i32;
        let height = (u64::from(extent.height) * side / source).max(1) as i32;
        let top = ((i64::from(area.top) + i64::from(area.bottom) - i64::from(height)) / 2)
            .max(i64::from(area.top)) as i32;
        let right = area.left.saturating_add(width);
        let gap = (scale * 4.).round() as i32;
        Some((
            RectPx {
                left: area.left,
                top,
                right,
                bottom: top.saturating_add(height),
            },
            right.saturating_add(gap),
        ))
    }
}
