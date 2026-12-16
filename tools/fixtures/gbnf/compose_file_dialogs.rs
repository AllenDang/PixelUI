use pixelui::desktop::{
    DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog, FileDialogMode,
    FileFilter,
};

const IMAGES: DialogId = DialogId(1);
const EXPORT: DialogId = DialogId(2);

fn request_for(id: DialogId) -> FileDialog {
    let images = id == IMAGES;
    FileDialog::Options {
        title: if images {
            "Import images"
        } else {
            "Choose export folder"
        }
        .into(),
        mode: if images {
            FileDialogMode::OpenMultiple
        } else {
            FileDialogMode::Folder
        },
        initial_directory: None,
        filters: if images {
            vec![FileFilter {
                name: "Images".into(),
                extensions: vec!["png".into(), "jpg".into()],
            }]
        } else {
            vec![]
        },
    }
}

fn choose(desktop: &mut DesktopAccess<'_>, id: DialogId) -> Result<bool, DesktopError> {
    if desktop.capabilities().file_dialog_options {
        desktop.request_file(id, request_for(id))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn selected(event: DesktopEvent) -> Option<usize> {
    match event {
        DesktopEvent::DialogComplete {
            id: IMAGES,
            choice: FileChoice::SelectedFiles(paths),
        } => Some(paths.len()),
        DesktopEvent::DialogComplete {
            id: EXPORT,
            choice: FileChoice::SelectedFolder(_),
        } => Some(1),
        _ => None,
    }
}

fn main() {
    let _invoke = choose;
    assert!(matches!(
        request_for(IMAGES),
        FileDialog::Options {
            mode: FileDialogMode::OpenMultiple,
            ..
        }
    ));
    assert!(matches!(
        request_for(EXPORT),
        FileDialog::Options {
            mode: FileDialogMode::Folder,
            ..
        }
    ));
    assert_eq!(
        selected(DesktopEvent::DialogComplete {
            id: IMAGES,
            choice: FileChoice::SelectedFiles(vec!["前橋.png".into(), "東京.jpg".into()])
        }),
        Some(2)
    );
    assert_eq!(
        selected(DesktopEvent::DialogComplete {
            id: EXPORT,
            choice: FileChoice::NoSelection
        }),
        None
    );
}

#[test]
fn retain_path_results_without_doing_io() {
    main();
}
