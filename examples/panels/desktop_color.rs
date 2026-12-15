use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::MeasuredLayout;
use pixelui::scene::{NodeId, Rgba, Scene};
use pixelui::widgets::{PickerSpec, Theme, WidgetError, WidgetMessage, Widgets};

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
    let spec = PickerSpec::ColorWithHex {
        value: INITIAL,
        palette: &PALETTE,
    };
    #[cfg(not(feature = "text-widgets"))]
    let spec = PickerSpec::Color {
        value: INITIAL,
        palette: &PALETTE,
    };
    let picker = widgets.mount_picker(scene, root, spec)?;
    Ok((
        MeasuredLayout::measure(&picker.layout())?,
        Box::new(|_, _, _| Ok(())),
    ))
}
