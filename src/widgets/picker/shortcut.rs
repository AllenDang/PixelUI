//! Window-local recorder for the toolkit's normalized primary-letter chords.
use super::*;
use crate::input::Shortcut;

pub(super) struct Recorder {
    id: ControlId,
    record: NodeId,
    status: NodeId,
    label: String,
}

impl Recorder {
    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let value = widgets.command_shortcut(self.id);
        widgets.set_label(
            scene,
            self.record,
            format!(
                "{}: {}",
                self.label,
                value.map_or_else(|| "None".into(), format_shortcut)
            ),
        )
    }
}

pub(in crate::widgets) fn format_shortcut(shortcut: Shortcut) -> String {
    let (letter, shift) = shortcut.components();
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!(
        "{primary}+{}{letter}",
        if shift { "Shift+" } else { "" },
        letter = char::from(letter)
    )
}

impl Widgets {
    /// Mount a recorder for an existing command in this window. Records on the
    /// focused button only. Escape or blur leaves the previous chord intact.
    pub fn mount_shortcut_recorder(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        id: ControlId,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(label)?;
        let live = self
            .control_node(id)
            .is_some_and(|node| scene.contains_node(node));
        if !live || !self.is_shortcut_command(id) || self.pickers.values().any(|p| matches!(&p.model, Model::Recorder(r) if r.id == id && scene.contains_node(r.record))) {
            return Err(WidgetError::InvalidCommand { id });
        }
        if label.is_empty() || label.len() > MAX_LABEL_BYTES - 32 {
            return Err(WidgetError::InvalidPicker);
        }
        self.mount_picker_body(scene, parent, None, |build| {
            let (record, record_leaf) =
                build.control(Part::RecordShortcut, label, button(), 184, 28)?;
            let (_, clear_leaf) =
                build.control(Part::ClearShortcut, "Clear shortcut", button(), 108, 28)?;
            let (status, status_leaf) = build.label("Activate to record a shortcut", 292, 19)?;
            build
                .widgets
                .set_text_role(build.scene, status, TextRole::Hint)?;
            build.measure(
                Model::Recorder(Recorder {
                    id,
                    record: record.node,
                    status,
                    label: label.into(),
                }),
                &LayoutNode::Column {
                    children: &[
                        LayoutNode::Row {
                            children: &[record_leaf, clear_leaf],
                            gap: GAP,
                        },
                        status_leaf,
                    ],
                    gap: GAP,
                },
            )
        })
    }

    pub(super) fn recorder_button(
        &mut self,
        scene: &mut Scene,
        root: NodeId,
        start: bool,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(Mounted {
            model: Model::Recorder(recorder),
            ..
        }) = self.pickers.get(&root)
        else {
            return Ok(None);
        };
        let (record, status) = (recorder.record, recorder.status);
        if start {
            self.focus_widget(scene, Some(record))?;
            self.active_recorder = Some((root, scene.focus_version()));
            self.set_label(scene, status, "Press a shortcut · Escape cancels".into())?;
            return Ok(None);
        }
        self.finish_recorder(scene, root, None)
    }

    fn cancel_recorder(&mut self, scene: &mut Scene, root: NodeId) -> Result<(), WidgetError> {
        self.active_recorder = None;
        if let Some(Mounted {
            model: Model::Recorder(recorder),
            ..
        }) = self.pickers.get(&root)
            && scene.contains_node(recorder.status)
        {
            self.set_label(
                scene,
                recorder.status,
                "Activate to record a shortcut".into(),
            )?;
        }
        Ok(())
    }

    fn finish_recorder(
        &mut self,
        scene: &mut Scene,
        root: NodeId,
        value: Option<Shortcut>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(Mounted {
            model: Model::Recorder(recorder),
            ..
        }) = self.pickers.get(&root)
        else {
            return Ok(None);
        };
        let (id, record, status) = (recorder.id, recorder.record, recorder.status);
        if self
            .control_node(id)
            .is_none_or(|node| !scene.contains_node(node))
            || !self.is_shortcut_command(id)
        {
            self.cancel_recorder(scene, root)?;
            self.set_label(scene, status, "Command no longer available".into())?;
            return Ok(None);
        }
        if let Some(value) = value
            && self.shortcuts.get(&value).is_some_and(|&other| other != id)
        {
            self.set_label(scene, status, "Shortcut in use · try another".into())?;
            return Ok(None);
        }
        let old = self.command_shortcut(id);
        if old != value {
            if let Some(old) = old {
                self.shortcuts.remove(&old);
            }
            if let Some(value) = value {
                self.shortcuts.insert(value, id);
            }
        }
        let text = format!(
            "{}: {}",
            recorder.label,
            value.map_or_else(|| "None".into(), format_shortcut)
        );
        self.set_label(scene, record, text)?;
        self.cancel_recorder(scene, root)?;
        Ok((old != value).then_some(WidgetMessage::ShortcutChanged {
            node: root,
            id,
            shortcut: value,
        }))
    }

    pub(in crate::widgets) fn recorder_input(
        &mut self,
        scene: &mut Scene,
        input: Input,
    ) -> Result<Option<Option<WidgetMessage>>, WidgetError> {
        let Some((root, focus_version)) = self.active_recorder else {
            return Ok(None);
        };
        let Some(Mounted {
            model: Model::Recorder(recorder),
            ..
        }) = self.pickers.get(&root)
        else {
            self.active_recorder = None;
            return Ok(None);
        };
        if matches!(input, Input::WindowFocused { focused: false })
            || scene.focus() != Some(recorder.record)
            || scene.focus_version() != focus_version
            || !self.accepts_input_owner(scene, recorder.record)
        {
            self.cancel_recorder(scene, root)?;
            return Ok(None);
        }
        let Input::Key {
            key,
            phase: Phase::Pressed,
        } = input
        else {
            return Ok(None);
        };
        match key {
            Key::Tab(_) => {
                self.cancel_recorder(scene, root)?;
                Ok(None)
            }
            Key::Escape => {
                self.cancel_recorder(scene, root)?;
                Ok(Some(None))
            }
            Key::Command(value) => self.finish_recorder(scene, root, Some(value)).map(Some),
            Key::Backspace | Key::Delete => self.finish_recorder(scene, root, None).map(Some),
            _ => Ok(Some(None)),
        }
    }
}
