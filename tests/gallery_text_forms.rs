#![cfg(all(
    feature = "desktop-services",
    feature = "accessibility",
    any(
        all(target_os = "macos", feature = "macos-native-shell-experiment"),
        all(
            target_os = "linux",
            target_env = "gnu",
            feature = "linux-native-shell-experiment"
        )
    )
))]

#[path = "../examples/panels/panel_support.rs"]
pub mod panel_support;
#[path = "../examples/panels/desktop_text_forms.rs"]
pub mod text_forms;

#[path = "../examples/panels/desktop_commands.rs"]
pub mod desktop_commands;

use accesskit::{Action, ActionRequest, NodeId, Role, TreeId};
use pixelui::{
    desktop::{DesktopError, NativeDesktopHost, NativeWidgetFrame, SceneAppError},
    input::Input,
    raster::ExtentPx,
    text::TextClipboard,
};

struct NoClipboard;

impl TextClipboard for NoClipboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        Err(DesktopError::UnsupportedClipboard)
    }

    fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
        Err(DesktopError::UnsupportedClipboard)
    }
}

fn deliver(
    host: &mut NativeDesktopHost,
    frame: &mut NativeWidgetFrame,
) -> Result<(), SceneAppError> {
    #[cfg(target_os = "linux")]
    host.dispatch_x11(frame, None, &mut NoClipboard, |_| unreachable!())?;
    #[cfg(target_os = "macos")]
    host.dispatch_appkit(frame, None, &mut NoClipboard)?;
    Ok(())
}

fn action(frame: &mut NativeWidgetFrame, target_node: NodeId, action: Action) {
    frame.accessibility_action(ActionRequest {
        action,
        target_node,
        target_tree: TreeId::ROOT,
        data: None,
    });
}

#[test]
fn ax_clear_query_does_not_interrupt_composition_or_exit() {
    let (window, handler) = text_forms::build().unwrap();
    let (mut host, mut windows) =
        NativeDesktopHost::initial_windows(vec![window], handler).unwrap();
    let mut frame = windows.next().unwrap();
    frame
        .resize(
            ExtentPx {
                width: 284,
                height: 297,
            },
            1.,
        )
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    let tree = frame.accessibility_tree().unwrap();
    let query = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::SearchInput)
        .unwrap()
        .0;
    let clear = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Clear query"))
        .unwrap()
        .0;
    action(&mut frame, query, Action::Focus);
    assert_eq!(frame.accessibility_tree().unwrap().focus, query);
    frame.preedit("ni", Some((2, 2)));
    action(&mut frame, clear, Action::Click);
    deliver(&mut host, &mut frame).expect("AX clear while composing must not exit the runner");
    let editor = frame.editor().unwrap();
    assert_eq!(editor.text(), "中文");
    assert_eq!(editor.display().marked, "ni");
    assert!(frame.commit("你"));
    deliver(&mut host, &mut frame).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "中文你");

    action(&mut frame, clear, Action::Click);
    deliver(&mut host, &mut frame).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "");
    frame.preedit("hao", Some((3, 3)));
    assert!(frame.commit("好"));
    deliver(&mut host, &mut frame).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "好");
}

#[test]
fn toolbar_shrink_transfers_focus_even_after_old_bounds_are_fully_clipped() {
    let (window, _) = desktop_commands::build().unwrap();
    let mut frame = NativeWidgetFrame::new(window).unwrap();
    frame
        .resize(
            ExtentPx {
                width: 380,
                height: 260,
            },
            1.,
        )
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    let tree = frame.accessibility_tree().unwrap();
    let settings = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Settings"))
        .unwrap();
    assert!(settings.1.bounds().unwrap().x0 >= 174.0);
    action(&mut frame, settings.0, Action::Focus);
    assert_eq!(frame.accessibility_tree().unwrap().focus, settings.0);
    frame
        .resize(
            ExtentPx {
                width: 140,
                height: 260,
            },
            1.,
        )
        .unwrap();
    let tree = frame.accessibility_tree().unwrap();
    assert_eq!(
        tree.nodes
            .iter()
            .find(|(id, _)| *id == tree.focus)
            .unwrap()
            .1
            .label(),
        Some("More >")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_editor_enter_submits_and_idle_escape_clears_the_real_gallery_query() {
    use pixelui::input::Key;
    let (window, handler) = text_forms::build().unwrap();
    let (mut host, mut windows) =
        NativeDesktopHost::initial_windows(vec![window], handler).unwrap();
    let mut frame = windows.next().unwrap();
    frame
        .resize(
            ExtentPx {
                width: 284,
                height: 297,
            },
            1.,
        )
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    let query = frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::SearchInput)
        .unwrap()
        .0;
    action(&mut frame, query, Action::Focus);
    assert!(frame.local_text_navigation(Key::Enter, false, false));
    deliver(&mut host, &mut frame).unwrap();
    assert!(frame.local_text_navigation(Key::Enter, false, true));
    assert!(!frame.has_pending_desktop_event());
    let status = frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some("Submissions"))
        .unwrap()
        .1;
    assert_eq!(status.numeric_value(), Some(1.));
    assert!(frame.local_text_navigation(Key::Escape, false, false));
    deliver(&mut host, &mut frame).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "");
    assert!(!frame.local_text_navigation(Key::Escape, false, false));
}
