//! Independent two-window consumer of the same public runner entry point.
use pixelui::{
    WindowOptions,
    desktop::{SceneWindow, WidgetWindow, run_desktop_windows},
    scene::{RectPx, Scene},
    widgets::{Theme, Widgets},
};
use std::error::Error;

pub fn panel(title: &str, width: u32) -> Result<WidgetWindow, Box<dyn Error>> {
    let theme = Theme::default();
    Ok(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: title.into(),
                width,
                height: 160,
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

pub fn main() -> Result<(), Box<dyn Error>> {
    run_desktop_windows(
        vec![
            panel("Runner fixture A", 260)?,
            panel("Runner fixture B", 320)?,
        ],
        |_, _, _, _| Ok(()),
    )?;
    Ok(())
}
