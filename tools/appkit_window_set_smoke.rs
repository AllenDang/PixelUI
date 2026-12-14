//! Unshipped runner probe. Copy under `examples/` in a disposable tree, declare
//! it as `[[example]]`, then build with `macos-native-shell-experiment`.
#[path = "../tools/example-probes/apps/gallery_appkit/ax.rs"]
mod ax;
#[path = "../tools/example-probes/apps/gallery_appkit/chooser.rs"]
mod chooser;
#[path = "../tools/example-probes/apps/gallery_appkit/clipboard.rs"]
mod clipboard;
#[path = "../tools/example-probes/apps/gallery_appkit/drops.rs"]
mod drops;
#[path = "../tools/example-probes/apps/gallery_appkit/quartz.rs"]
mod quartz;
#[path = "../tools/example-probes/apps/gallery_appkit/shell.rs"]
mod shell;
#[path = "../tools/example-probes/apps/gallery_appkit/view.rs"]
mod view;

use pixelui::{
    WindowOptions,
    desktop::{NativeDesktopHost, SceneWindow, WidgetWindow},
    scene::{RectPx, Scene},
    widgets::{Theme, Widgets},
};

fn panel(title: &str, width: u32, height: u32) -> Result<WidgetWindow, Box<dyn std::error::Error>> {
    let theme = Theme::default();
    Ok(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: title.into(),
                width,
                height,
            },
            scene: Scene::new(RectPx {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            })?,
            layout: None,
            background: theme.workspace,
        },
        widgets: Widgets::new(theme)?,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (host, windows) = NativeDesktopHost::appkit_windows(
        vec![
            panel("AppKit initial window A", 240, 150)?,
            panel("AppKit initial window B", 300, 180)?,
        ],
        Box::new(|_, _, _, _| Ok(())),
    )?;
    Ok(shell::run(host, windows)?)
}
