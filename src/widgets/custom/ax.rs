//! Map single-node custom semantics to the same retained accessibility route.

use super::*;
use accesskit::{Action, Node, Role};

fn descriptor(entry: &Entry) -> Option<CustomAccessibility<'_>> {
    let semantics = entry.widget.accessibility()?;
    let checked = if semantics.role == CustomRole::Label {
        check_static_text(semantics.name)
    } else {
        Widgets::check_label(semantics.name)
    };
    if semantics.name.trim().is_empty() || checked.is_err() {
        return None;
    }
    if let CustomRole::Slider { min, max, value } = semantics.role
        && !(min.is_finite() && max.is_finite() && min < max && min <= value && value <= max)
    {
        return None;
    }
    Some(semantics)
}

fn supported(role: CustomRole, action: Action) -> Option<CustomAction> {
    match (role, action) {
        (CustomRole::Button, Action::Click) => Some(CustomAction::Activate),
        (CustomRole::Slider { value, max, .. }, Action::Increment) if value < max => {
            Some(CustomAction::Increment)
        }
        (CustomRole::Slider { value, min, .. }, Action::Decrement) if value > min => {
            Some(CustomAction::Decrement)
        }
        _ => None,
    }
}

impl CustomWidgets {
    pub(in crate::widgets) fn ax_node(
        &self,
        id: NodeId,
        name_override: Option<&str>,
        interactive: bool,
    ) -> Option<Node> {
        let entry = self.0.get(&id)?;
        let Some(semantics) = descriptor(entry) else {
            let mut node = Node::new(Role::GenericContainer);
            if let Some(name) = name_override {
                node.set_label(name);
            }
            return Some(node);
        };
        let mut node = Node::new(match semantics.role {
            CustomRole::Canvas => Role::Canvas,
            CustomRole::Label => Role::Label,
            CustomRole::Button => Role::Button,
            CustomRole::Slider { .. } => Role::Slider,
        });
        if semantics.role == CustomRole::Label {
            node.set_value(name_override.unwrap_or(semantics.name));
        } else {
            node.set_label(name_override.unwrap_or(semantics.name));
        }
        if let CustomRole::Slider { min, max, value } = semantics.role {
            node.set_min_numeric_value(min);
            node.set_max_numeric_value(max);
            node.set_numeric_value(value);
        }
        if interactive {
            for action in [Action::Click, Action::Increment, Action::Decrement] {
                if supported(semantics.role, action).is_some() {
                    node.add_action(action);
                }
            }
        }
        Some(node)
    }

    /// The caller has already verified the target scene and modal scope.
    pub(in crate::widgets) fn ax_event(
        &mut self,
        scene: &mut Scene,
        id: NodeId,
        action: Action,
        interactive: bool,
    ) -> Option<WidgetMessage> {
        let entry = self.0.get_mut(&id)?;
        if interactive
            && let Some(action) = descriptor(entry).and_then(|spec| supported(spec.role, action))
        {
            return entry
                .event(scene, id, CustomEvent::Accessibility(action))
                .message(id);
        }
        None
    }
}
