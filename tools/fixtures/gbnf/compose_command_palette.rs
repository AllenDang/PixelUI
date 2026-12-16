use pixelui::{
    controls::ControlId,
    input::Shortcut,
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{PaletteCommand, Theme, WidgetMessage, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let export = ControlId(42);
    let palette = widgets.mount_command_palette(
        &mut scene,
        None,
        "Commands".into(),
        Shortcut::new('K', false).unwrap(),
        vec![PaletteCommand {
            id: export,
            title: "Export PNG".into(),
            keywords: "save render image".into(),
            shortcut: Shortcut::new('E', true),
            enabled: true,
        }],
    )?;
    let _layout = MeasuredLayout::measure(&palette.layout())?;
    let message = WidgetMessage::CommandInvoked {
        node: palette.node,
        id: export,
    };
    if let WidgetMessage::CommandInvoked { node, id } = message {
        assert_eq!((node, id), (palette.node, export));
    }
    Ok(())
}

#[test]
fn compose_palette_command() {
    main().unwrap();
}
