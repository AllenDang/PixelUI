//! Two initial windows and a scoped child, driven from outside the process.
use pixelui::{
    WindowOptions,
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    desktop::{DesktopEvent, SceneWindow, WidgetWindow},
    scene::{NodeSpec, RectPx, Rgba, Scene},
    widgets::{Theme, Widget, WidgetError, WidgetMessage, Widgets},
};
use pixelui_linux_native_shell_probe::gallery_linux::run_desktop_windows;
use std::{cell::Cell, error::Error, rc::Rc};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn panel(title: &str) -> Result<(WidgetWindow, pixelui::scene::NodeId), WidgetError> {
    let theme = Theme::default();
    let mut scene = Scene::new(rect(0, 0, 250, 140))?;
    let mut widgets = Widgets::new(theme)?;
    let mut add = |bounds, widget, input| -> Result<_, WidgetError> {
        let node = scene.insert(NodeSpec {
            parent: None,
            bounds,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: input,
            focusable: input,
        })?;
        widgets.bind(&scene, node, widget)?;
        Ok(node)
    };
    add(
        rect(10, 10, 230, 48),
        Widget::Control {
            id: ControlId(1),
            label: "Advance".into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Secondary),
                enabled: true,
            },
        },
        true,
    )?;
    let label = add(
        rect(10, 65, 230, 100),
        Widget::Label {
            text: "Waiting".into(),
        },
        false,
    )?;
    Ok((
        WidgetWindow {
            view: SceneWindow {
                options: WindowOptions {
                    title: title.into(),
                    width: 250,
                    height: 140,
                },
                scene,
                layout: None,
                background: theme.workspace,
            },
            widgets,
        },
        label,
    ))
}

fn activated(event: DesktopEvent) -> bool {
    matches!(event, DesktopEvent::Widget(WidgetMessage::Control(event))
        if event.control == ControlId(1) && event.change == ControlChange::Activated)
}

fn main() -> Result<(), Box<dyn Error>> {
    let (first, first_label) = panel("Runner fixture A")?;
    let (second, second_label) = panel("Runner fixture B")?;
    let (child, child_label) = panel("Runner fixture child")?;
    let shared_count = Rc::new(Cell::new(0));
    let shared = shared_count.clone();
    let child_count = Rc::new(Cell::new(0));
    let scoped = child_count.clone();
    let mut pending = Some(child);
    run_desktop_windows(
        vec![first, second],
        move |event, scene, widgets, desktop| {
            if activated(event) {
                let next = shared.get() + 1;
                shared.set(next);
                widgets.set_label(
                    scene,
                    if next == 1 { first_label } else { second_label },
                    format!("Shared {next}"),
                )?;
                if next == 2
                    && let Some(child) = pending.take()
                {
                    let scoped = scoped.clone();
                    desktop.open_window(child, move |event, scene, widgets, _| {
                        if activated(event) {
                            scoped.set(scoped.get() + 1);
                            widgets.set_label(
                                scene,
                                child_label,
                                format!("Scoped {}", scoped.get()),
                            )?;
                        }
                        Ok(())
                    })?;
                }
            }
            Ok(())
        },
    )?;
    assert_eq!(shared_count.get(), 2);
    assert_eq!(child_count.get(), 1);
    Ok(())
}
