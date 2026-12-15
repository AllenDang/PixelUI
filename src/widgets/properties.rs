//! Bound presentation and state reads, without exposing unchecked mutable borrows.

use super::*;
use crate::controls::ButtonStyle;

impl Widgets {
    /// Read a live built-in binding, including the current control spec, not its initial value.
    /// Custom bindings are read with `custom_widget`.
    pub fn widget(&self, scene: &Scene, node: NodeId) -> Option<&Widget> {
        scene.contains_node(node).then_some(())?;
        self.by_node.get(&node)
    }

    pub(super) fn sync_control_spec(&mut self, node: NodeId, id: ControlId) {
        if let Some(Widget::Control { spec, .. }) = self.by_node.get_mut(&node) {
            *spec = self.controls.state(id).expect("bound control");
        }
    }

    /// Change button presentation without activating the command or changing its enabled state.
    pub fn set_button_style(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        style: ButtonStyle,
    ) -> Result<bool, WidgetError> {
        let node = self
            .control_node(id)
            .ok_or(ControlError::Unknown { control: id })?;
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        if !self.controls.button_style(id, style)? {
            return Ok(false);
        }
        self.sync_control_spec(node, id);
        scene.invalidate_content(node);
        self.invalidate_command_items(scene, id);
        Ok(true)
    }

    pub fn set_skin(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        skin: Option<Skin>,
    ) -> Result<(), WidgetError> {
        let Some(Widget::Control { skin: old, .. }) = self.property_binding(scene, node)? else {
            return Err(WidgetError::IncompatibleProperty { node });
        };
        if old.is_some() || skin.is_some() {
            *old = skin;
            scene.invalidate_content(node);
        }
        Ok(())
    }

    /// Replace an image or canvas source, preserving the binding and canvas view policy.
    pub fn set_image(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        image: Image,
    ) -> Result<(), WidgetError> {
        match self.property_binding(scene, node)? {
            Some(Widget::Image(old)) => *old = image,
            Some(Widget::PixelCanvas(canvas)) => canvas.replace_image(image),
            _ => return Err(WidgetError::IncompatibleProperty { node }),
        }
        if self.canvas_drag == Some(node) {
            self.cancel_drag();
        }
        scene.invalidate_content(node);
        Ok(())
    }

    pub fn set_status(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        kind: StatusKind,
    ) -> Result<bool, WidgetError> {
        let Some(Widget::Status { kind: old, .. }) = self.property_binding(scene, node)? else {
            return Err(WidgetError::IncompatibleProperty { node });
        };
        if std::mem::replace(old, kind) == kind {
            return Ok(false);
        }
        scene.invalidate_content(node);
        Ok(true)
    }

    pub fn label_format(&self, scene: &Scene, node: NodeId) -> Option<&LabelFormat> {
        self.widget(scene, node)?;
        self.label_formats.get(&node)
    }

    pub fn text_role(&self, scene: &Scene, node: NodeId) -> Option<TextRole> {
        self.widget(scene, node)?;
        Some(self.text_roles.get(&node).copied().unwrap_or_default())
    }

    fn property_binding(
        &mut self,
        scene: &Scene,
        node: NodeId,
    ) -> Result<Option<&mut Widget>, WidgetError> {
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        Ok(self.by_node.get_mut(&node))
    }
}
