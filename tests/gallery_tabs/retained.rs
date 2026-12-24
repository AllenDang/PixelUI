use super::gallery;
use accesskit::{Node, Role};
use pixelui::{desktop::DesktopError, text::TextClipboard};
use pixelui::{
    desktop::{DesktopEvent, NativeDesktopHost, NativeWidgetFrame},
    input::{Input, Key, Phase, PointerButton},
    raster::ExtentPx,
    scene::{FocusDirection, PointPx},
};

struct Gallery {
    host: NativeDesktopHost,
    frame: Box<NativeWidgetFrame>,
}

impl Gallery {
    fn new() -> Self {
        Self::observing(|_| {})
    }

    fn observing(observe: impl FnMut(&DesktopEvent) + 'static) -> Self {
        Self::mount(gallery::build().unwrap(), observe)
    }

    fn mount(
        (window, mut handler): (pixelui::desktop::WidgetWindow, gallery::DesktopHandler),
        mut observe: impl FnMut(&DesktopEvent) + 'static,
    ) -> Self {
        let extent = ExtentPx {
            width: window.view.options.width,
            height: window.view.options.height,
        };
        let callback = Box::new(
            move |event,
                  scene: &mut pixelui::scene::Scene,
                  widgets: &mut pixelui::widgets::Widgets,
                  access: &mut pixelui::desktop::DesktopAccess<'_>| {
                observe(&event);
                handler(event, scene, widgets, access)
            },
        );
        let (host, mut frames) =
            NativeDesktopHost::initial_windows(vec![window], callback).unwrap();
        let mut frame = frames.next().unwrap();
        assert!(frames.next().is_none());
        frame.resize(extent, 1.).unwrap();
        frame
            .input(Input::WindowFocused { focused: true }, false)
            .unwrap();
        Self { host, frame }
    }

    fn nodes(&mut self) -> Vec<Node> {
        self.frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .map(|(_, node)| node)
            .collect()
    }

    fn has(&mut self, label: &str) -> bool {
        self.nodes()
            .iter()
            .any(|n| n.label() == Some(label) || n.value() == Some(label))
    }

    fn combo_value(&mut self, label: &str) -> String {
        self.nodes()
            .into_iter()
            .find(|node| node.role() == Role::ComboBox && node.label() == Some(label))
            .and_then(|node| node.value().map(str::to_owned))
            .unwrap_or_else(|| panic!("no visible ComboBox named {label}"))
    }

    fn bounds(&mut self, name: &str) -> accesskit::Rect {
        self.nodes()
            .into_iter()
            .find(|node| node.label() == Some(name) || node.value() == Some(name))
            .and_then(|node| node.bounds())
            .unwrap_or_else(|| panic!("no visible node named {name}"))
    }

    fn send(&mut self, event: Input) {
        self.frame.input(event, false).unwrap();
        self.dispatch_pending(None);
    }

    fn dispatch_pending(
        &mut self,
        clipboard: Option<&mut dyn TextClipboard<Error = DesktopError>>,
    ) {
        #[cfg(target_os = "linux")]
        {
            let mut clipboard = clipboard;
            while self.frame.has_pending_desktop_event() {
                assert!(
                    self.host
                        .dispatch_with_chooser(
                            &mut self.frame,
                            None,
                            clipboard.as_mut().map(|backend| &mut **backend
                                as &mut dyn TextClipboard<Error = DesktopError>),
                            |_| panic!("unexpected native chooser"),
                        )
                        .unwrap()
                        .is_none()
                );
            }
        }
        #[cfg(target_os = "macos")]
        {
            let outcome = self
                .host
                .dispatch_pending(&mut self.frame, None, clipboard.unwrap_or(&mut NoClipboard))
                .unwrap();
            assert!(outcome.window.is_none() && outcome.dialog.is_none());
        }
    }

    fn open_workspace(&mut self, category: &str, workspace: &str) {
        self.click(Role::Tab, category);
        self.click(Role::Tab, workspace);
    }

    fn click(&mut self, role: Role, name: &str) {
        let bounds = self
            .nodes()
            .iter()
            .find_map(|node| {
                (node.role() == role && node.label() == Some(name))
                    .then(|| node.bounds())
                    .flatten()
            })
            .unwrap_or_else(|| panic!("no visible {role:?} named {name}"));
        self.click_at(PointPx {
            x: ((bounds.x0 + bounds.x1) / 2.) as i32,
            y: ((bounds.y0 + bounds.y1) / 2.) as i32,
        });
    }

    fn click_at(&mut self, position: PointPx) {
        self.send(Input::PointerMoved { position });
        for phase in [Phase::Pressed, Phase::Released] {
            self.send(Input::PointerButton {
                button: PointerButton::Primary,
                phase,
            });
        }
    }

    fn press(&mut self, key: Key) {
        for phase in [Phase::Pressed, Phase::Released] {
            self.send(Input::Key { key, phase });
        }
    }

    fn capture(&mut self, name: &str) {
        let output = std::env::var_os("PIXELUI_GALLERY_CAPTURE");
        self.frame
            .submit(None, |extent, words, _| {
                assert_eq!(words.len(), (extent.width * extent.height) as usize);
                if let Some(path) = output {
                    let mut ppm =
                        format!("P6\n{} {}\n255\n", extent.width, extent.height).into_bytes();
                    for word in words {
                        ppm.extend_from_slice(&word.to_be_bytes()[1..]);
                    }
                    std::fs::write(
                        std::path::PathBuf::from(path).join(format!("{name}.ppm")),
                        ppm,
                    )?;
                }
                Ok(())
            })
            .unwrap();
    }
}

#[cfg(target_os = "macos")]
struct NoClipboard;

#[cfg(target_os = "macos")]
impl TextClipboard for NoClipboard {
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        Ok(None)
    }
    fn write_text(&mut self, _: &str) -> Result<(), Self::Error> {
        Ok(())
    }
}

mod clipboard_intents;
mod composites;
mod navigation_intents;
mod panel_intents;
mod studio;
mod visuals;
mod workspaces;
