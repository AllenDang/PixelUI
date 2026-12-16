//! Public mutations of a bound outline use the same model as input and AX.

use super::*;
use crate::{
    scene::Scene,
    widgets::{OutlineError, OutlineItem, Widget, Widgets},
};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineUpdateError {
    UnknownNode { node: NodeId },
    NotOutline { node: NodeId },
    Data(OutlineError),
}

impl fmt::Display for OutlineUpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for OutlineUpdateError {}

impl Widgets {
    pub fn outline_model(&self, node: NodeId) -> Option<&OutlineModel> {
        match self.by_node.get(&node)? {
            Widget::Outline(view) => Some(view.model()),
            _ => None,
        }
    }

    #[cfg(feature = "text-widgets")]
    pub(in crate::widgets) fn replace_picker_outline(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        items: Vec<OutlineItem>,
    ) -> Result<(), WidgetError> {
        self.update_outline(
            scene,
            node,
            |model| model.replace_projection(items, false),
            |changed| *changed,
        )
        .map(|_| ())
        .map_err(|_| WidgetError::InvalidPicker)
    }

    /// Refresh an already-bound outline. See [`OutlineModel::replace_items`]
    /// for selection and expansion rules. No callback is replayed.
    pub fn replace_outline_items(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        items: Vec<OutlineItem>,
    ) -> Result<bool, OutlineUpdateError> {
        self.update_outline(
            scene,
            node,
            |model| model.replace_items(items),
            |changed| *changed,
        )
    }

    /// Apply a programmatic selection or disclosure action and return the
    /// result synchronously. Does not enqueue `OutlineChanged`.
    pub fn edit_outline(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        action: OutlineAction,
    ) -> Result<OutlineChange, OutlineUpdateError> {
        self.update_outline(
            scene,
            node,
            |model| model.apply(action),
            |change| *change != OutlineChange::Unchanged,
        )
    }

    fn update_outline<T>(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        edit: impl FnOnce(&mut OutlineModel) -> Result<T, OutlineError>,
        changed: impl FnOnce(&T) -> bool,
    ) -> Result<T, OutlineUpdateError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(OutlineUpdateError::UnknownNode { node })?;
        let Some(Widget::Outline(view)) = self.by_node.get_mut(&node) else {
            return Err(OutlineUpdateError::NotOutline { node });
        };
        let result = edit(&mut view.model).map_err(OutlineUpdateError::Data)?;
        if changed(&result) {
            view.reveal_selection(bounds, self.dropdown_scale);
            scene.invalidate_content(node);
        }
        Ok(result)
    }
}
