use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::MeasuredLayout;
use pixelui::scene::{NodeId, Rgba, Scene};
use pixelui::widgets::{PickerSpec, Theme, Widget, WidgetError, WidgetMessage, Widgets};
#[cfg(feature = "text-widgets")]
use pixelui::{
    layout::LayoutNode,
    raster::{ExtentPx, Pixel},
    widgets::{AssetItem, AssetSpec, GradientStop, Image, ListSelectionMode, RowKey},
};

const INITIAL: Rgba = Rgba {
    red: 197,
    green: 93,
    blue: 61,
    alpha: 255,
};
const PALETTE: [(&str, Rgba); 2] = [
    ("Ember", INITIAL),
    (
        "Mist",
        Rgba {
            red: 150,
            green: 201,
            blue: 255,
            alpha: 128,
        },
    ),
];

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler =
    Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    let size = layout.preferred();
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Color picker",
                [size.width, size.height + 21],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        handler,
    ))
}

pub fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, DemoHandler), Box<dyn std::error::Error>> {
    #[cfg(feature = "text-widgets")]
    let spec = PickerSpec::ColorStudio {
        value: INITIAL,
        palette: &PALETTE,
    };
    #[cfg(not(feature = "text-widgets"))]
    let spec = PickerSpec::Color {
        value: INITIAL,
        palette: &PALETTE,
    };
    let picker = if root.is_some() {
        widgets.mount_picker_popup(scene, root, "Color", spec)?
    } else {
        widgets.mount_picker(scene, root, spec)?
    };
    let layout = MeasuredLayout::measure(&picker.layout())?;
    #[cfg(feature = "text-widgets")]
    let layout = if root.is_some() {
        let items = [
            ("Lantern sketch", "Image"),
            ("Cloud brush", "Brush"),
            ("Square badge", "Icon"),
            ("Moon badge", "Icon"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (label, kind))| {
            let extent = ExtentPx {
                width: 16,
                height: 12,
            };
            let pixels = (0..extent.height)
                .flat_map(|y| {
                    (0..extent.width).map(move |x| {
                        let on = match i {
                            0 => {
                                (3..=12).contains(&x)
                                    && (2..=9).contains(&y)
                                    && (x % 3 == 0 || y % 3 == 0)
                            }
                            1 => (x as i32 - y as i32).abs() < 3,
                            2 => (4..=11).contains(&x) && (2..=9).contains(&y),
                            _ => {
                                let dx = x as i32 - 8;
                                let dy = y as i32 - 6;
                                dx * dx + dy * dy < 26
                                    && ((dx - 3) * (dx - 3) + (dy - 2) * (dy - 2) > 17)
                            }
                        };
                        if on {
                            Pixel::from_straight(PALETTE[i % PALETTE.len()].1)
                        } else {
                            Pixel::TRANSPARENT
                        }
                    })
                })
                .collect();
            Ok::<_, WidgetError>(AssetItem {
                key: RowKey(i as u64),
                label: label.into(),
                kind: kind.into(),
                thumbnail: Some(Image::new(extent, pixels)?),
                preview: None,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
        let assets = widgets.mount_asset_picker(
            scene,
            root,
            "Choose assets",
            AssetSpec {
                items,
                mode: ListSelectionMode::Multiple,
                selected: vec![],
            },
        )?;
        let gradient = widgets.mount_gradient_picker(
            scene,
            root,
            "Gradient",
            vec![
                GradientStop {
                    key: RowKey(41),
                    offset: 0,
                    color: INITIAL,
                },
                GradientStop {
                    key: RowKey(42),
                    offset: 1000,
                    color: PALETTE[1].1,
                },
            ],
        )?;
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &[picker.layout(), assets.layout(), gradient.layout()],
            gap: 3,
        })?
    } else {
        layout
    };
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            if let WidgetMessage::CanvasPicked { node, texel } = event
                && let Some(Widget::PixelCanvas(canvas)) = widgets.widget(scene, node)
                && let Some(color) = canvas.sample_color(texel)
            {
                match widgets.preview_picker_color(scene, picker.node, color) {
                    Ok(_) => {}
                    #[cfg(feature = "text-widgets")]
                    Err(WidgetError::Text(pixelui::text::TextError::CompositionActive)) => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(())
        }),
    ))
}
