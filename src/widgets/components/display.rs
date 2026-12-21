//! Passive retained display components. Bounds are window-local physical pixels;
//! use the returned node IDs as layout leaves to size and position them.

use crate::{
    raster::{ExtentPx, Pixmap},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{
        CustomAccessibility, CustomPaint, CustomRole, CustomWidget, Image, LabelAlign, LabelFormat,
        LabelLayout, LabelOverflow, MAX_LABEL_BYTES, StatusKind, TextRole, Theme, Widget,
        WidgetError, Widgets,
        appearance::color,
        pixel::{inset, unit},
    },
};

/// The visual emphasis of a badge or inline alert. Use text as well as color
/// to communicate the meaning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Error,
}

impl Tone {
    fn background(self, theme: Theme) -> Rgba {
        let base = theme.pressed;
        let tint = match self {
            Self::Neutral => return base,
            Self::Info => color(128, 184, 240),
            Self::Success => color(142, 202, 155),
            Self::Warning => theme.accent,
            Self::Error => color(245, 149, 142),
        };
        let mix = |a, b| ((u16::from(a) * 3 + u16::from(b)) / 4) as u8;
        Rgba {
            red: mix(base.red, tint.red),
            green: mix(base.green, tint.green),
            blue: mix(base.blue, tint.blue),
            alpha: base.alpha,
        }
    }
}

/// Mount a short, centered label on a tone-colored rectangular badge. Use
/// [`Widgets::set_label`] to change its text.
pub fn badge(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    text: impl Into<String>,
    tone: Tone,
) -> Result<NodeId, WidgetError> {
    centered_label(
        widgets,
        scene,
        parent,
        bounds,
        text.into(),
        tone.background(widgets.theme),
    )
}

/// Mount a centered key cap for a key or shortcut label, such as `Esc` or
/// `Ctrl+K`. This does not register a shortcut or respond to key presses.
pub fn key_badge(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    key: impl Into<String>,
) -> Result<NodeId, WidgetError> {
    centered_label(
        widgets,
        scene,
        parent,
        bounds,
        key.into(),
        widgets.theme.surface,
    )
}

/// Mount a one-line status banner in the ordinary scene flow, with the native
/// status symbol and accessibility semantics. It never sets focus or modality.
/// Use [`Widgets::set_label`] to change the message.
pub fn alert(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    message: impl Into<String>,
    tone: Tone,
) -> Result<NodeId, WidgetError> {
    let label = message.into();
    Widgets::check_label(&label)?;
    let kind = match tone {
        Tone::Neutral | Tone::Info => StatusKind::Info,
        Tone::Success => StatusKind::Success,
        Tone::Warning => StatusKind::Warning,
        Tone::Error => StatusKind::Error,
    };
    let node = insert(scene, parent, bounds, tone.background(widgets.theme))?;
    widgets.bind(scene, node, Widget::Status { label, kind })?;
    Ok(node)
}

/// Mount a static, decorative loading block. Give it the same preferred size
/// as the content it will replace. Use a status or spinner for a spoken label.
pub fn skeleton(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
) -> Result<NodeId, WidgetError> {
    let node = insert(scene, parent, bounds, TRANSPARENT)?;
    widgets.bind_custom(scene, node, Skeleton(widgets.theme.surface))?;
    Ok(node)
}

/// Avatar contents. With no image, the first initials of the name are shown.
/// The full name is exposed to assistive technology in either case.
pub struct Avatar {
    name: String,
    image: Option<Image>,
}

impl Avatar {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            image: None,
        }
    }

    pub fn with_image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }
}

/// Mount a centered circular avatar. Photos are cropped around the center;
/// rectangular bounds use their shorter side as the diameter.
pub fn avatar(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    avatar: Avatar,
) -> Result<NodeId, WidgetError> {
    Widgets::check_label(&avatar.name)?;
    let face = Face::from_image(&avatar.name, avatar.image);
    let display = Avatars {
        faces: vec![face],
        name: avatar.name,
        grouped: false,
    };
    let node = insert(scene, parent, bounds, TRANSPARENT)?;
    widgets.bind_custom(scene, node, display)?;
    Ok(node)
}

/// Replace a standalone avatar's photo. Pass `None` to show its initials again.
pub fn set_avatar_image(
    widgets: &mut Widgets,
    scene: &mut Scene,
    node: NodeId,
    image: Option<Image>,
) -> Result<(), WidgetError> {
    if !scene.contains_node(node) {
        return Err(WidgetError::UnknownNode { node });
    }
    let Some(display) = widgets
        .custom_widget::<Avatars>(scene, node)
        .filter(|a| !a.grouped)
    else {
        return Err(WidgetError::IncompatibleProperty { node });
    };
    let face = Face::from_image(&display.name, image);
    widgets.edit_custom::<Avatars, _>(scene, node, |a| a.faces[0] = face);
    Ok(())
}

/// Mount a leading-aligned row of overlapping avatars as one layout leaf.
/// Shows at most `max_visible` people followed by a `+N` count when needed.
/// Size the leaf for the desired diameter and roughly three quarters of that
/// width for each additional avatar; a narrower leaf shrinks the whole row.
/// Assistive technology reads the visible names and remaining count together.
pub fn avatar_group(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    avatars: impl IntoIterator<Item = Avatar>,
    max_visible: usize,
) -> Result<NodeId, WidgetError> {
    let mut faces = Vec::new();
    let mut names = String::new();
    let mut names_fit = true;
    let mut hidden = 0;
    for avatar in avatars {
        Widgets::check_label(&avatar.name)?;
        if faces.len() == max_visible {
            hidden += 1;
            continue;
        }
        faces.push(Face::from_image(&avatar.name, avatar.image));
        names_fit &= append_name(&mut names, &avatar.name);
    }
    let total = faces.len() + hidden;
    if hidden != 0 {
        let count = format!("+{hidden}");
        names_fit &= append_name(&mut names, &count);
        faces.push(Face::OverflowCount(count));
    }
    if !names_fit {
        names = format!("{total} avatars");
    }
    let node = insert(scene, parent, bounds, TRANSPARENT)?;
    widgets.bind_custom(
        scene,
        node,
        Avatars {
            faces,
            name: names,
            grouped: true,
        },
    )?;
    Ok(node)
}

/// Mount read-only term/value labels in source order, initially with empty
/// bounds. Place the returned pairs with ordinary `LayoutNode` leaves: for
/// aligned columns, use a column of rows with matching term preferred widths;
/// for stacked details, use a column of term/value leaves. Both labels wrap.
pub fn description_list(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    entries: &[(&str, &str)],
) -> Result<Vec<[NodeId; 2]>, WidgetError> {
    for &(term, value) in entries {
        Widgets::check_label(term)?;
        Widgets::check_label(value)?;
    }
    let empty = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut pairs = Vec::with_capacity(entries.len());
    let mut created = Vec::new();
    let result = (|| {
        for &(term, value) in entries {
            let mut label = |text: &str, role| {
                let node = insert(scene, parent, empty, TRANSPARENT)?;
                created.push(node);
                widgets.bind(scene, node, Widget::Label { text: text.into() })?;
                widgets.set_text_role(scene, node, role)?;
                layout_label(widgets, scene, node, LabelAlign::Left, LabelOverflow::Wrap)?;
                Ok::<_, WidgetError>(node)
            };
            pairs.push([label(term, TextRole::Hint)?, label(value, TextRole::Ui)?]);
        }
        Ok(pairs)
    })();
    if result.is_err() {
        for node in created {
            let _ = scene.remove(node);
        }
    }
    result
}

const TRANSPARENT: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};

fn insert(
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    fill: Rgba,
) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent,
        bounds,
        fill,
        visible: true,
        hit_testable: false,
        focusable: false,
    })?)
}

fn centered_label(
    widgets: &mut Widgets,
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    text: String,
    fill: Rgba,
) -> Result<NodeId, WidgetError> {
    Widgets::check_label(&text)?;
    let node = insert(scene, parent, bounds, fill)?;
    widgets.bind(scene, node, Widget::Label { text })?;
    layout_label(
        widgets,
        scene,
        node,
        LabelAlign::Center,
        LabelOverflow::Ellipsis,
    )?;
    Ok(node)
}

fn layout_label(
    widgets: &mut Widgets,
    scene: &mut Scene,
    node: NodeId,
    align: LabelAlign,
    overflow: LabelOverflow,
) -> Result<(), WidgetError> {
    widgets.format_label(
        scene,
        node,
        LabelFormat {
            layout: LabelLayout { align, overflow },
            icon: None,
        },
    )
}

struct Skeleton(Rgba);

impl CustomWidget for Skeleton {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let bounds = paint.bounds();
        let side = bounds
            .right
            .abs_diff(bounds.left)
            .min(bounds.bottom.abs_diff(bounds.top));
        let step = unit(paint.scale()).min((side.saturating_sub(1) / 4) as i32);
        paint.fill(
            RectPx {
                left: bounds.left + step,
                right: bounds.right - step,
                ..bounds
            },
            self.0,
        );
        // Paint each side separately so a translucent theme is not blended twice.
        for (left, right) in [
            (bounds.left, bounds.left + step),
            (bounds.right - step, bounds.right),
        ] {
            paint.fill(
                RectPx {
                    left,
                    right,
                    top: bounds.top + step,
                    bottom: bounds.bottom - step,
                },
                self.0,
            );
        }
    }
}

fn append_name(names: &mut String, name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    let separator = if names.is_empty() { "" } else { ", " };
    if names.len() + separator.len() + name.len() > MAX_LABEL_BYTES {
        return false;
    }
    names.push_str(separator);
    names.push_str(name);
    true
}

fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    let Some(first) = letters.next() else {
        return "?".into();
    };
    [Some(first), letters.next()]
        .into_iter()
        .flatten()
        .flat_map(char::to_uppercase)
        .collect()
}

enum Face {
    Photo(Image),
    Text(String),
    OverflowCount(String),
}

impl Face {
    fn from_image(name: &str, image: Option<Image>) -> Self {
        match image {
            Some(image) => Self::Photo(image),
            None => Self::Text(initials(name)),
        }
    }
}

struct Avatars {
    faces: Vec<Face>,
    name: String,
    grouped: bool,
}

impl CustomWidget for Avatars {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        if self.faces.is_empty() {
            return;
        }
        let bounds = paint.bounds();
        let width = i64::from(bounds.right) - i64::from(bounds.left);
        let height = i64::from(bounds.bottom) - i64::from(bounds.top);
        let extra = self.faces.len() as i64 - 1;
        let side = (width * 4 / (4 + extra * 3)).min(height).min(width);
        if side == 0 {
            return;
        }
        let top = i64::from(bounds.top) + (height - side) / 2;
        let left = i64::from(bounds.left) + if self.grouped { 0 } else { (width - side) / 2 };
        let rim = if self.grouped {
            i64::from(unit(paint.scale())).min((side - 1) / 4)
        } else {
            0
        };
        let workspace = paint.theme.workspace;
        let ring = color(workspace.red, workspace.green, workspace.blue);
        for (index, face) in self.faces.iter().enumerate() {
            let x = left + index as i64 * side * 3 / 4;
            let mut square = RectPx {
                left: x as i32,
                top: top as i32,
                right: (x + side) as i32,
                bottom: (top + side) as i32,
            };
            if rim > 0 {
                circle_rows(square, paint.clip(), |span| paint.fill(span, ring));
                let rim = rim as i32;
                square = RectPx {
                    left: square.left + rim,
                    top: square.top + rim,
                    right: square.right - rim,
                    bottom: square.bottom - rim,
                };
            }
            paint_face(paint, square, face);
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        (!self.name.is_empty()).then_some(CustomAccessibility {
            name: &self.name,
            role: CustomRole::Canvas,
        })
    }
}

fn circle_rows(square: RectPx, clip: RectPx, mut fill: impl FnMut(RectPx)) {
    let Some(clip) = clip.intersect(square) else {
        return;
    };
    let radius = f64::from(square.right.abs_diff(square.left)) / 2.;
    let origin = i64::from(square.left);
    for y in clip.top..clip.bottom {
        let dy = f64::from(y.abs_diff(square.top)) + 0.5 - radius;
        let dx = (radius * radius - dy * dy).sqrt();
        let left = (origin + (radius - dx - 0.5).ceil() as i64).max(i64::from(clip.left)) as i32;
        let right =
            (origin + (radius + dx - 0.5).floor() as i64 + 1).min(i64::from(clip.right)) as i32;
        if left < right {
            fill(RectPx {
                left,
                right,
                top: y,
                bottom: y + 1,
            });
        }
    }
}

fn paint_face(paint: &mut CustomPaint<'_, '_>, square: RectPx, face: &Face) {
    let background = paint.theme.surface;
    match face {
        Face::Photo(image) => {
            let extent = image.extent();
            let crop = extent.width.min(extent.height);
            let stride = extent.width as usize;
            let offset = ((extent.height - crop) / 2) as usize * stride
                + ((extent.width - crop) / 2) as usize;
            let source = Pixmap::new(
                &image.pixels()[offset..],
                ExtentPx {
                    width: crop,
                    height: crop,
                },
                stride,
            )
            .expect("center crop of a validated image");
            // Each scanline limits writes but samples from the full square,
            // so clipping never moves or rescales the photo.
            circle_rows(square, paint.clip(), |span| {
                paint.canvas.fill(span, background);
                paint.canvas.blit_nearest(&source, square, span);
            });
        }
        Face::Text(text) | Face::OverflowCount(text) => {
            circle_rows(square, paint.clip(), |span| {
                paint.canvas.fill(span, background)
            });
            let side = square.right.abs_diff(square.left);
            // Confine lettering to a square inscribed in the circle.
            let area = inset(square, (u64::from(side) * 5 / 32) as i32);
            let Some(clip) = area.intersect(paint.clip()) else {
                return;
            };
            let layout = LabelLayout {
                align: LabelAlign::Center,
                overflow: LabelOverflow::Ellipsis,
            };
            let preferred = side as f32 * 0.46;
            let size = preferred
                .min(area.right.abs_diff(area.left) as f32 / (text.chars().count() as f32 * 0.8));
            let theme = paint.theme;
            let is_count = matches!(face, Face::OverflowCount(_));
            #[cfg(not(feature = "pixel-font-zh-hans"))]
            if theme.pixel_text
                && (!is_count || crate::widgets::bitmap::fits(text, area, size))
                && crate::widgets::bitmap::formatted(
                    paint.canvas,
                    text,
                    area,
                    clip,
                    (size, theme.text),
                    layout,
                )
            {
                return;
            }
            let (size, pixel_text) = if is_count {
                fit_overflow_count(paint, text, area, preferred, size)
            } else {
                (size, theme.pixel_text)
            };
            paint.text.backend.draw_label(
                paint.canvas,
                text,
                area,
                clip,
                (size, theme.text, pixel_text),
                layout,
            );
        }
    }
}

fn fit_overflow_count(
    paint: &mut CustomPaint<'_, '_>,
    text: &str,
    area: RectPx,
    preferred: f32,
    _pixel_size: f32,
) -> (f32, bool) {
    let width = area.right.abs_diff(area.left) as f32;
    let height = area.bottom.abs_diff(area.top) as f32;
    let backend = &mut paint.text.backend;
    #[cfg(feature = "pixel-font-zh-hans")]
    if paint.theme.pixel_text
        && _pixel_size * 1.22 <= height
        && backend.shaped_label_width(text, _pixel_size, true) <= width
    {
        return (_pixel_size, true);
    }
    // Try a narrower system face before falling back to ellipsis. Don't
    // shrink the count below a size at which the digits can still be read.
    const MIN_FONT_PX: f32 = 8.;
    let preferred = preferred.min(height / 1.22).clamp(MIN_FONT_PX, 512.);
    let advance = backend.shaped_label_width(text, preferred, false);
    let font = if advance > width {
        (preferred * (width - 1.).max(0.) / advance).max(MIN_FONT_PX)
    } else {
        preferred
    };
    (font, false)
}

#[cfg(test)]
mod tests;
