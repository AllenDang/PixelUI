//! An ordinary retained app: type a note, add it to an initially empty list,
//! then keep typing in the same field. Ctrl/Command+S is the same Add action.

use pixelui::{
    WindowOptions,
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    desktop::{SceneWindow, WidgetWindow, run_interactive_windows},
    input::Shortcut,
    layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene, SceneError},
    text::{Edit, TextOptions},
    widgets::{
        List, ListRow, MAX_LABEL_BYTES, RowKey, TextField, Theme, Widget, WidgetError,
        WidgetMessage, Widgets,
    },
};
use std::error::Error;

const ADD: ControlId = ControlId(1);

pub(crate) struct Notes {
    pub(crate) draft: NodeId,
    pub(crate) list: NodeId,
    pub(crate) notes: Vec<ListRow>,
}

impl Notes {
    pub(crate) fn event(
        &mut self,
        event: WidgetMessage,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        if !matches!(event, WidgetMessage::Control(change)
            if change.control == ADD && change.change == ControlChange::Activated)
        {
            return Ok(());
        }
        let draft = widgets
            .text_editor(self.draft)
            .ok_or(WidgetError::NotTextField { node: self.draft })?;
        // An accessibility client can invoke Add while the draft keeps focus.
        if draft.is_composing() {
            return Ok(());
        }
        let text = draft.text().trim();
        if text.is_empty() {
            return Ok(());
        }
        let row = ListRow::item(RowKey(self.notes.len() as u64), text);
        self.notes.push(row);
        if let Err(error) = widgets.replace_list_rows(scene, self.list, self.notes.clone()) {
            self.notes.pop();
            return Err(error);
        }
        widgets.edit_text(scene, self.draft, Edit::ReplaceAll(""))?;
        match widgets.focus_widget(scene, Some(self.draft)) {
            // A very small window may temporarily clip the field completely.
            Ok(()) | Err(WidgetError::Scene(SceneError::NotFocusable { .. })) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

pub(crate) fn build() -> Result<(WidgetWindow, Notes), Box<dyn Error>> {
    let options = WindowOptions {
        title: "快速笔记".into(),
        width: 400,
        height: 300,
    };
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 400,
        bottom: 300,
    })?;
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme)?;
    let mut bind = |widget, interactive| {
        // The measured layout supplies bounds before the first frame.
        let node = scene.insert(NodeSpec {
            parent: None,
            bounds: RectPx {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        widgets.bind_managed(&scene, node, widget)?;
        Ok::<_, WidgetError>(node)
    };
    let label = bind(
        Widget::Label {
            text: "新笔记".into(),
        },
        false,
    )?;
    // Here the note is also its display label, so bound the single-line draft
    // to the published label limit rather than truncating on submit.
    let draft = bind(
        Widget::TextField(Box::new(TextField::new(
            TextOptions {
                max_document_bytes: MAX_LABEL_BYTES,
                ..TextOptions::default()
            },
            String::new(),
        )?)),
        true,
    )?;
    let add = bind(
        Widget::Control {
            id: ADD,
            label: "添加笔记".into(),
            skin: None,
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Button(ButtonStyle::Primary),
            },
        },
        true,
    )?;
    let list = bind(Widget::List(List::from_rows(24, vec![])?), true)?;
    widgets.label_field(&mut scene, draft, Some(label))?;
    widgets.bind_text_submit(&mut scene, draft, Some(ADD))?;
    widgets.bind_shortcut(ADD, Shortcut::new('s', false).unwrap())?;
    let leaf = |node, height| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width: 240, height },
    };
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        gap: 6,
        stretch_child: 3,
        children: &[
            leaf(label, 24),
            leaf(draft, 34),
            leaf(add, 32),
            leaf(list, 48),
        ],
    })?;
    let window = WidgetWindow {
        view: SceneWindow {
            options,
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    };
    Ok((
        window,
        Notes {
            draft,
            list,
            notes: Vec::new(),
        },
    ))
}

pub(crate) fn main() -> Result<(), Box<dyn Error>> {
    let (window, mut notes) = build()?;
    run_interactive_windows(vec![window], move |event, scene, widgets| {
        notes.event(event, scene, widgets)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pixelui::{controls::ControlAction, layout::Scale};

    #[test]
    fn notes_callback_updates_the_bound_list_and_reuses_the_editor() {
        let (mut window, mut app) = build().unwrap();
        window.validate().unwrap();
        let scene = &mut window.view.scene;
        let widgets = &mut window.widgets;
        for placement in window
            .view
            .layout
            .as_ref()
            .unwrap()
            .arrange(
                LogicalSize {
                    width: 400,
                    height: 300,
                },
                Scale::new(1.25).unwrap(),
            )
            .unwrap()
        {
            scene.set_bounds(placement.node, placement.bounds).unwrap();
        }
        for (index, text) in ["你好，世界", "第二条笔记"].into_iter().enumerate() {
            widgets
                .edit_text(scene, app.draft, Edit::Insert(text))
                .unwrap();
            let edit = WidgetMessage::TextChanged {
                node: app.draft,
                revision: widgets.text_editor(app.draft).unwrap().revision(),
            };
            app.event(edit, scene, widgets).unwrap();
            assert_eq!(app.notes.len(), index, "editing alone must not submit");
            let button = widgets
                .perform(scene, ADD, ControlAction::Activate)
                .unwrap();
            app.event(WidgetMessage::Control(button), scene, widgets)
                .unwrap();
            assert_eq!(widgets.text_editor(app.draft).unwrap().text(), "");
            assert_eq!(scene.focus(), Some(app.draft));
            assert_eq!(app.notes[index].label, text);
            widgets
                .set_list_selection_keys(scene, app.list, &[RowKey(index as u64)])
                .unwrap();
            assert_eq!(
                widgets.list_selected_keys(app.list).unwrap(),
                [RowKey(index as u64)]
            );
        }
    }
}
