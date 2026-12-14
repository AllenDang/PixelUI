#![cfg(all(
    feature = "text-widgets",
    feature = "desktop-services",
    feature = "accessibility"
))]

#[path = "../examples/gallery.rs"]
pub mod gallery;

#[test]
fn gallery_builds_all_sections_in_one_compact_window() {
    let (window, _) = gallery::build().unwrap();
    let size = window.view.layout.as_ref().unwrap().preferred();
    assert_eq!(size.width, window.view.options.width);
    assert_eq!(size.height, window.view.options.height);
    assert!(size.width <= 880 && size.height <= 500, "{size:?}");
}

#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(
        target_os = "linux",
        target_env = "gnu",
        feature = "linux-native-shell-experiment"
    )
))]
mod retained {
    use super::gallery;
    use accesskit::{Node, Role};
    #[cfg(target_os = "macos")]
    use pixelui::{desktop::DesktopError, text::TextClipboard};
    use pixelui::{
        desktop::{NativeDesktopHost, NativeWidgetFrame},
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
            let (window, callback) = gallery::build().unwrap();
            let extent = ExtentPx {
                width: window.view.options.width,
                height: window.view.options.height,
            };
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

        fn bounds(&mut self, name: &str) -> accesskit::Rect {
            self.nodes()
                .into_iter()
                .find(|node| node.label() == Some(name) || node.value() == Some(name))
                .and_then(|node| node.bounds())
                .unwrap_or_else(|| panic!("no visible node named {name}"))
        }

        fn send(&mut self, event: Input) {
            self.frame.input(event, false).unwrap();
            #[cfg(target_os = "linux")]
            while self.frame.has_pending_desktop_event() {
                assert!(
                    self.host
                        .dispatch_wayland(&mut self.frame, None, None, |_| panic!(
                            "unexpected native chooser"
                        ))
                        .unwrap()
                        .is_none()
                );
            }
            #[cfg(target_os = "macos")]
            {
                let outcome = self
                    .host
                    .dispatch_appkit(&mut self.frame, None, &mut NoClipboard)
                    .unwrap();
                assert!(outcome.window.is_none() && outcome.sheet.is_none());
            }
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
            self.send(Input::PointerMoved {
                position: PointPx {
                    x: ((bounds.x0 + bounds.x1) / 2.) as i32,
                    y: ((bounds.y0 + bounds.y1) / 2.) as i32,
                },
            });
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

    #[test]
    fn category_clicks_show_two_sections_without_remounting_or_opening_windows() {
        let mut app = Gallery::new();
        app.capture("controls");
        assert!(app.has("2026-12"));
        app.click(Role::Button, "Next");
        assert!(app.has("2027-01"));
        app.click(Role::Tab, "Text");
        assert!(!app.has("CONTROLS & STATUS"));
        app.click(Role::TextInput, "Text field");
        assert!(app.frame.type_character('界'));
        let text = app.frame.editor().unwrap().text().to_owned();
        app.click(Role::Tab, "Data");
        assert!(app.frame.editor().is_none());
        app.click(Role::Tab, "Text");
        app.click(Role::TextInput, "Text field");
        assert_eq!(app.frame.editor().unwrap().text(), text);

        let pages = [
            ("Text", ["TEXT & COMPOSITION", "SEARCH & PASSWORD"]),
            ("Data", ["TABLES", "OUTLINE & INSPECTOR"]),
            ("Navigation", ["TABS & FORMS", "SCROLL & LAZY TILES"]),
            ("Drawing", ["COLOR & OPACITY", "PIXEL CANVAS & IMAGE"]),
            ("Desktop", ["COMMANDS & OVERLAYS", "CLIPBOARD & FILES"]),
            ("Controls", ["CONTROLS & STATUS", "CALENDAR & TIME"]),
        ];
        for (tab, cards) in pages {
            app.click(Role::Tab, tab);
            app.capture(&tab.to_ascii_lowercase());
            for (other, titles) in pages {
                for title in titles {
                    assert_eq!(app.has(title), other == tab, "{tab}: {title}");
                }
            }
            let cards: Vec<_> = app
                .nodes()
                .iter()
                .filter_map(|n| {
                    n.value()
                        .filter(|name| cards.contains(name))
                        .map(|_| n.bounds().unwrap())
                })
                .collect();
            assert_eq!(cards.len(), 2, "{tab}");
            assert_eq!(cards[0].y0, cards[1].y0, "{tab}");
            assert_eq!(cards[1].x0 - cards[0].x1, 8., "{tab}");
        }
        assert!(app.has("2027-01"));
    }

    #[test]
    fn layout_tab_reflows_and_keeps_live_split_and_layer_state() {
        let mut app = Gallery::new();
        assert!(!app.has("FLOW / RESIZE TO WRAP"));
        app.click(Role::Tab, "Layout");
        app.capture("layout-wide");
        for title in [
            "ROW / HORIZONTAL",
            "COLUMN / STACK",
            "STRIP / ONLY FLEX GROWS",
            "GRID / 3 COLS",
            "FLOW / RESIZE TO WRAP",
            "LAYER / SHARED BOUNDS",
            "SPLIT / DRAG DIVIDER",
        ] {
            assert!(app.has(title));
        }
        assert_eq!(app.bounds("R1").y0, app.bounds("R3").y0);
        assert!(app.bounds("R1").x1 < app.bounds("R2").x0);
        assert_eq!(app.bounds("C1").x0, app.bounds("C3").x0);
        assert!(app.bounds("C1").y1 < app.bounds("C2").y0);
        assert_eq!(app.bounds("G1").x0, app.bounds("G4").x0);
        assert_eq!(app.bounds("G1").y0, app.bounds("G3").y0);
        assert!(app.bounds("G1").y1 < app.bounds("G4").y0);
        assert_eq!(app.bounds("F1").y0, app.bounds("F6 WIDE").y0);
        let fixed = app.bounds("FIX 1").width();
        let flex = app.bounds("FLEX").width();

        app.frame
            .resize(
                ExtentPx {
                    width: 600,
                    height: 478,
                },
                1.,
            )
            .unwrap();
        app.capture("layout-narrow");
        assert_eq!(app.bounds("FIX 1").width(), fixed);
        assert_eq!(app.bounds("FIX 2").width(), fixed);
        assert!(app.bounds("FLEX").width() < flex);
        assert_eq!(app.bounds("G1").x0, app.bounds("G4").x0);
        assert!(app.bounds("F1").y1 < app.bounds("F6 WIDE").y0);

        assert_eq!(app.bounds("FRONT"), app.bounds("BACK"));
        app.click(Role::Switch, "Show front layer");
        assert!(!app.has("FRONT") && app.has("BACK"));
        let pane = app.bounds("LEFT PANE");
        let divider = app.bounds("Pane divider");
        let x = ((divider.x0 + divider.x1) / 2.) as i32;
        let y = ((divider.y0 + divider.y1) / 2.) as i32;
        app.send(Input::PointerMoved {
            position: PointPx { x, y },
        });
        app.send(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        });
        app.send(Input::PointerMoved {
            position: PointPx { x: x + 24, y },
        });
        app.send(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        });
        app.capture("layout-interactions");
        let dragged = app.bounds("LEFT PANE");
        assert!(dragged.width() > pane.width());

        app.click(Role::Tab, "Drawing");
        assert!(!app.has("LEFT PANE"));
        app.click(Role::Tab, "Layout");
        assert_eq!(app.bounds("LEFT PANE"), dragged);
        assert!(!app.has("FRONT"));
    }

    #[test]
    fn panes_fill_the_window_and_expensive_views_grow_without_losing_editor_state() {
        let mut app = Gallery::new();
        app.click(Role::Tab, "Data");
        let original = app.bounds("Table");
        app.frame
            .resize(
                ExtentPx {
                    width: 1120,
                    height: 680,
                },
                1.,
            )
            .unwrap();
        app.capture("data-wide");
        let table = app.bounds("Table");
        assert!(table.width() > original.width() + 100.);
        assert!(table.height() > original.height() + 150.);
        assert_eq!(app.bounds("Outline").y1, table.y1);
        let panes: Vec<_> = app
            .nodes()
            .into_iter()
            .filter(|node| node.role() == Role::ScrollView)
            .collect();
        assert_eq!(panes.len(), 2);
        let first = panes[0].bounds().unwrap();
        let second = panes[1].bounds().unwrap();
        assert_eq!(first.x0, 8.);
        assert_eq!(second.x0 - first.x1, 8.);
        assert_eq!(second.x1, 1112.);
        assert_eq!((first.y1, second.y1), (672., 672.));
        assert!(
            panes
                .iter()
                .all(|node| node.scroll_x_max().unwrap_or(0.) == 0.)
        );

        app.click(Role::Tab, "Drawing");
        app.capture("drawing-wide");
        let canvas = app.bounds("Pixel canvas");
        assert!(canvas.width() > 324. && canvas.height() > 450.);
        app.click(Role::Tab, "Text");
        app.click(Role::TextInput, "Text field");
        assert!(app.frame.type_character('界'));
        let saved = app.frame.editor().unwrap().text().to_owned();
        app.send(Input::PointerLeft);
        let notes = |app: &mut Gallery| {
            app.nodes()
                .into_iter()
                .find(|node| node.role() == Role::MultilineTextInput)
                .unwrap()
                .bounds()
                .unwrap()
        };
        assert!(notes(&mut app).height() > 250.);
        app.frame
            .resize(
                ExtentPx {
                    width: 426,
                    height: 350,
                },
                1.,
            )
            .unwrap();
        app.capture("text-narrow");
        assert_eq!(app.frame.editor().unwrap().text(), saved);
        let narrow_notes = notes(&mut app);
        assert!(narrow_notes.height() < 190. && narrow_notes.y1 <= 342.);
        assert!(app.bounds("Layout").y0 > app.bounds("Controls").y0);
        assert!(
            app.nodes()
                .iter()
                .any(|node| node.role() == Role::ScrollView
                    && node.scroll_x_max().unwrap_or(0.) > 0.)
        );
    }

    #[test]
    fn keyboard_focus_and_overlay_stay_in_the_active_workspace() {
        let mut app = Gallery::new();
        app.press(Key::Tab(FocusDirection::Forward));
        app.press(Key::Tab(FocusDirection::Forward));
        app.press(Key::Enter);
        assert!(app.has("TEXT & COMPOSITION"));
        app.click(Role::Tab, "Desktop");
        assert!(!app.has("More >"));
        app.frame
            .resize(
                ExtentPx {
                    width: 520,
                    height: 478,
                },
                1.,
            )
            .unwrap();
        app.click(Role::Button, "More >");
        app.capture("overflow");
        assert!(app.has("Settings"));
        app.press(Key::Escape);
        app.click(Role::Button, "Inspect");
        app.capture("overlay");
        assert!(app.has("SNAP: Cmd/Ctrl+G"));
        app.press(Key::Escape);
        assert!(!app.has("SNAP: Cmd/Ctrl+G"));
        app.click(Role::Tab, "Drawing");
        app.click(Role::Button, "MENU  >");
        app.capture("canvas-menu");
        assert!(app.has("OPEN DIALOG"));
        app.press(Key::Escape);
        app.frame
            .resize(
                ExtentPx {
                    width: 764,
                    height: 513,
                },
                1.25,
            )
            .unwrap();
        app.click(Role::Tab, "Navigation");
        app.capture("narrow");
        assert!(app.has("SCROLL & LAZY TILES"));
    }
}
