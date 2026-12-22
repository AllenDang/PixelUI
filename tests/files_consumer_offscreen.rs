//! Drive the real two-window file consumer without launching a picker.
#![cfg(target_os = "macos")]

#[path = "fixtures/files.rs"]
mod files;
#[path = "api_consumers_offscreen/harness.rs"]
mod harness;

use accesskit::Role;
use harness::*;
use pixelui::{
    desktop::{
        DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog, FileEvent,
        NativeDesktopHost,
    },
    input::Input,
    scene::{NodeId, Scene},
    widgets::Widgets,
};
use std::{cell::RefCell, rc::Rc};

const _: fn() -> Result<(), Box<dyn std::error::Error>> = files::main;

// Record the scene context supplied by the retained host without substituting
// our own application routing. Both tests execute the callback used by main.
fn observe_files(
    a: files::Document,
    b: files::Document,
    mut record: impl FnMut(NodeId, &DesktopEvent) + 'static,
) -> impl FnMut(DesktopEvent, &mut Scene, &mut Widgets, &mut DesktopAccess<'_>) -> Result<(), DesktopError>
{
    let fields = [a.field, b.field];
    let mut handler = files::shared_handler(a, b);
    move |event, scene, widgets, access| {
        let field = fields
            .into_iter()
            .find(|&field| scene.contains_node(field))
            .expect("registered test scene");
        record(field, &event);
        handler(event, scene, widgets, access)
    }
}

#[test]
fn real_two_window_callback_defers_save_before_focus_loss_then_cancels_each_request() {
    let (first, a) = files::build("一", "上午-é.txt").unwrap();
    let (second, b) = files::build("二", "下午-é.txt").unwrap();
    let [first_field, second_field] = [a.field, b.field];
    let completions = Rc::new(RefCell::new(Vec::new()));
    let seen = completions.clone();
    let callback = observe_files(a, b, move |field, event| {
        if let DesktopEvent::DialogComplete { id, choice } = event {
            seen.borrow_mut().push((field, *id, choice.clone()));
        }
    });
    let (mut host, frames) =
        NativeDesktopHost::initial_windows(vec![first, second], Box::new(callback)).unwrap();
    for (mut frame, field, filename) in frames
        .zip([first_field, second_field])
        .zip(["上午-é.txt", "下午-é.txt"])
        .map(|((frame, field), name)| (frame, field, name))
    {
        resize(&mut frame, 420);
        send(&mut frame, Input::WindowFocused { focused: true });
        let draft = center(find(&mut frame, |n| n.role() == Role::MultilineTextInput).unwrap());
        let save = center(find(&mut frame, |n| n.label() == Some("保存")).unwrap());
        click(&mut frame, draft);
        assert_eq!(frame.text_node(), Some(field));
        assert!(frame.commit("草稿"));
        host.dispatch_pending(&mut frame, None, &mut NoClipboard)
            .unwrap();
        for mark in ["候選", ""] {
            if mark.is_empty() {
                assert!(frame.begin_preedit());
            } else {
                frame.preedit(mark, None);
            }
            click(&mut frame, save);
            let reply = host
                .dispatch_pending(&mut frame, None, &mut NoClipboard)
                .unwrap();
            assert!(
                reply.dialog.is_none(),
                "Save must not request a picker while the draft is composing"
            );
            let editor = frame.editor().unwrap();
            assert_eq!(editor.text(), "草稿");
            assert!(editor.is_composing());
            assert_eq!(editor.display().marked, mark);
            assert!(frame.cancel_preedit());
        }
        click(&mut frame, save);
        let (id, request) = host
            .dispatch_pending(&mut frame, None, &mut NoClipboard)
            .unwrap()
            .dialog
            .unwrap();
        assert_eq!(id, DialogId(1));
        assert!(
            matches!(request, FileDialog::Save { suggested_name, .. } if suggested_name == filename)
        );
        host.complete_dialog(&mut frame, id, FileChoice::NoSelection, &mut NoClipboard)
            .unwrap();
        click(&mut frame, draft);
        assert_eq!(frame.editor().unwrap().text(), "草稿");
    }
    assert_eq!(
        *completions.borrow(),
        [
            (first_field, DialogId(1), FileChoice::NoSelection),
            (second_field, DialogId(1), FileChoice::NoSelection)
        ]
    );
}

#[test]
fn first_event_unicode_drop_changes_only_the_target_status_not_either_draft() {
    let (first, a) = files::build("一", "上午-é.txt").unwrap();
    let (second, b) = files::build("二", "下午-é.txt").unwrap();
    let second_field = b.field;
    let deliveries = Rc::new(RefCell::new(Vec::new()));
    let seen = deliveries.clone();
    let callback = observe_files(a, b, move |field, event| {
        if let DesktopEvent::File(FileEvent::Dropped(path)) = event {
            seen.borrow_mut().push((field, path.clone()));
        }
    });
    let (mut host, mut frames) =
        NativeDesktopHost::initial_windows(vec![first, second], Box::new(callback)).unwrap();
    let mut frames = [frames.next().unwrap(), frames.next().unwrap()];
    let drafts = ["左側の草稿", "右側-é 草稿"];
    for (frame, draft) in frames.iter_mut().zip(drafts) {
        resize(frame, 420);
        send(frame, Input::WindowFocused { focused: true });
        let point = center(find(frame, |n| n.role() == Role::MultilineTextInput).unwrap());
        click(frame, point);
        assert!(frame.commit(draft));
        let result = host
            .dispatch_pending(frame, None, &mut NoClipboard)
            .unwrap();
        assert!(result.dialog.is_none() && result.window.is_none());
    }
    let revisions = frames
        .each_ref()
        .map(|frame| frame.editor().unwrap().revision());
    let path = std::path::PathBuf::from("筆記/未開封-é.txt");
    let result = host
        .dispatch_pending(
            &mut frames[1],
            Some(FileEvent::Dropped(path.clone())),
            &mut NoClipboard,
        )
        .unwrap();
    assert!(result.dialog.is_none() && result.window.is_none());
    assert_eq!(*deliveries.borrow(), [(second_field, path)]);
    for (index, frame) in frames.iter_mut().enumerate() {
        let editor = frame.editor().unwrap();
        assert_eq!(
            (editor.text(), editor.revision()),
            (drafts[index], revisions[index])
        );
        let status = if index == 0 {
            "Ready"
        } else {
            "Path received; use Open to read a file"
        };
        assert!(
            find(frame, |n| n.label() == Some(status)
                || n.value() == Some(status))
            .is_some()
        );
    }
}

#[test]
fn selected_unicode_open_loads_only_the_requesting_document() {
    use std::{fs, path::PathBuf, time::SystemTime};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let unique = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("pixelui-open-{}-{unique}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let scratch = Scratch(dir);
    let path = scratch.0.join("读取-é-筆記.txt");
    let from_disk = "一行目 café\n二行目 😀";
    fs::write(&path, from_disk).unwrap();

    let (first, a) = files::build("一", "上午-é.txt").unwrap();
    let (second, b) = files::build("二", "下午-é.txt").unwrap();
    let fields = [a.field, b.field];
    let completions = Rc::new(RefCell::new(Vec::new()));
    let seen = completions.clone();
    let callback = observe_files(a, b, move |field, event| {
        if let DesktopEvent::DialogComplete { id, choice } = event {
            seen.borrow_mut().push((field, *id, choice.clone()));
        }
    });
    let (mut host, mut frames) =
        NativeDesktopHost::initial_windows(vec![first, second], Box::new(callback)).unwrap();
    let [mut a, mut b] = [frames.next().unwrap(), frames.next().unwrap()];
    let draft_point =
        |frame: &mut _| center(find(frame, |n| n.role() == Role::MultilineTextInput).unwrap());
    let mut revisions = Vec::new();
    for (frame, field, text) in [
        (&mut a, fields[0], "左側の草稿"),
        (&mut b, fields[1], "右側-é 草稿"),
    ] {
        resize(frame, 420);
        send(frame, Input::WindowFocused { focused: true });
        let draft = draft_point(frame);
        click(frame, draft);
        assert_eq!(frame.text_node(), Some(field));
        assert!(frame.commit(text));
        host.dispatch_pending(frame, None, &mut NoClipboard)
            .unwrap();
        let revision = frame.editor().unwrap().revision();
        let open = center(
            find(frame, |n| {
                n.role() == Role::Button && n.label() == Some("打开")
            })
            .unwrap(),
        );
        click(frame, open);
        let result = host
            .dispatch_pending(frame, None, &mut NoClipboard)
            .unwrap();
        assert!(result.window.is_none());
        assert!(
            matches!(result.dialog, Some((DialogId(1), FileDialog::Open { title })) if title == "打开笔记")
        );
        click(frame, draft);
        assert_eq!(
            (
                frame.editor().unwrap().text(),
                frame.editor().unwrap().revision()
            ),
            (text, revision)
        );
        revisions.push(revision);
    }

    let status_is = |frame: &mut _, status| {
        find(frame, |node| {
            node.role() == Role::Label && node.value() == Some(status)
        })
        .is_some()
    };
    for (frame, text, revision) in [
        (&mut a, "左側の草稿", revisions[0]),
        (&mut b, "右側-é 草稿", revisions[1]),
    ] {
        let editor = frame.editor().unwrap();
        assert_eq!((editor.text(), editor.revision()), (text, revision));
        assert!(status_is(frame, "Choosing path…"));
    }

    assert!(
        host.complete_dialog(
            &mut b,
            DialogId(1),
            FileChoice::Selected(path.clone()),
            &mut NoClipboard
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(b.editor().unwrap().text(), from_disk);
    let opened_revision = b.editor().unwrap().revision();
    assert_ne!(opened_revision, revisions[1]);
    assert!(status_is(&mut b, "Opened"));
    assert_eq!(a.editor().unwrap().text(), "左側の草稿");
    assert_eq!(a.editor().unwrap().revision(), revisions[0]);
    assert!(status_is(&mut a, "Choosing path…"));

    assert!(
        host.complete_dialog(
            &mut a,
            DialogId(1),
            FileChoice::NoSelection,
            &mut NoClipboard
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(a.editor().unwrap().text(), "左側の草稿");
    assert_eq!(a.editor().unwrap().revision(), revisions[0]);
    assert!(status_is(&mut a, "No file selected"));
    assert_eq!(b.editor().unwrap().text(), from_disk);
    assert_eq!(b.editor().unwrap().revision(), opened_revision);
    assert!(status_is(&mut b, "Opened"));
    assert_eq!(fs::read_to_string(&path).unwrap(), from_disk);
    assert_eq!(
        *completions.borrow(),
        [
            (fields[1], DialogId(1), FileChoice::Selected(path)),
            (fields[0], DialogId(1), FileChoice::NoSelection),
        ]
    );
}
