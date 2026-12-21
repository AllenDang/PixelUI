//! Retained disclosure sections. The application places the headers and body
//! roots; these components own expansion and body visibility, not geometry or
//! animation. A hidden body keeps its subtree and widget state. Change
//! expansion through the control, not by writing the body's visibility.

use std::{collections::HashSet, sync::Arc};

use crate::{
    controls::{ControlAction, ControlError, ControlId, ControlKind, ControlSpec},
    input::Key,
    scene::{NodeId, Scene, SceneError},
    widgets::{ControlHandle, Widget, WidgetError, WidgetEvent, Widgets},
};

/// One disclosure header and its retained body root. The header must be an
/// unbound, focusable, hit-testable node outside the body subtree. The header
/// and body may share a parent; mount the body content under `content`.
pub struct DisclosureSectionSpec {
    pub id: ControlId,
    pub trigger: NodeId,
    pub content: NodeId,
    pub label: String,
    pub expanded: bool,
}

/// A handle to a native disclosure control and its bound body.
#[derive(Clone, Copy, Debug)]
pub struct Collapsible {
    id: ControlId,
    handle: ControlHandle,
    content: NodeId,
}

impl Collapsible {
    /// Bind a disclosure header and apply its initial expansion immediately.
    pub fn bind(
        scene: &mut Scene,
        widgets: &mut Widgets,
        section: DisclosureSectionSpec,
    ) -> Result<Self, WidgetError> {
        validate_section(scene, widgets, &section)?;
        bind_section(scene, widgets, section)
    }

    /// Read the current expansion, or `None` for a foreign or retired section.
    pub fn expanded(&self, scene: &Scene, widgets: &Widgets) -> Option<bool> {
        if !scene.contains_node(self.content)
            || widgets.control_handle(scene, self.id) != Some(self.handle)
        {
            return None;
        }
        match widgets.state(self.id)?.kind {
            ControlKind::Disclosure { expanded } => Some(expanded),
            _ => None,
        }
    }

    /// Set expansion through the same control path as user actions. In a
    /// single accordion, opening this section also closes the open peer.
    /// Returns the header's event without replaying a user callback.
    pub fn set_expanded(
        &self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        expanded: bool,
    ) -> Result<WidgetEvent, WidgetError> {
        if !scene.contains_node(self.content) {
            return Err(WidgetError::UnknownNode { node: self.content });
        }
        widgets.perform_handle(scene, self.handle, ControlAction::SetExpanded(expanded))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccordionMode {
    /// At most one section may be open. Activating the open header closes it.
    #[default]
    Single,
    /// Each section expands and collapses independently.
    Multiple,
}

/// An ordered group of disclosure sections. Up/Down move between eligible
/// headers without wrapping, and Home/End move to the first/last eligible
/// header. Navigation moves focus without changing expansion.
#[derive(Debug)]
pub struct Accordion {
    sections: Vec<Collapsible>,
}

impl Accordion {
    /// Bind all headers and apply their initial expansion. Each header and
    /// body must be distinct, and no body may contain another body or header
    /// in this accordion. Single mode rejects more than one expanded section.
    /// Invalid specifications leave the scene and widget registry unchanged.
    /// For user actions only the activated header emits an event; read other
    /// sections after that event to observe any automatic collapse.
    pub fn bind(
        scene: &mut Scene,
        widgets: &mut Widgets,
        mode: AccordionMode,
        sections: Vec<DisclosureSectionSpec>,
    ) -> Result<Self, WidgetError> {
        let mut ids = HashSet::with_capacity(sections.len());
        let mut triggers = HashSet::with_capacity(sections.len());
        let mut initial_open = false;
        for section in &sections {
            validate_section(scene, widgets, section)?;
            if !ids.insert(section.id) {
                return Err(ControlError::Duplicate {
                    control: section.id,
                }
                .into());
            }
            if !triggers.insert(section.trigger) {
                return Err(WidgetError::DuplicateNode {
                    node: section.trigger,
                });
            }
            if mode == AccordionMode::Single && section.expanded {
                if initial_open {
                    return Err(WidgetError::InvalidCommand { id: section.id });
                }
                initial_open = true;
            }
            if sections.iter().any(|other| {
                scene.in_subtree(section.content, other.trigger)
                    || (other.id != section.id && scene.in_subtree(section.content, other.content))
            }) {
                return Err(WidgetError::InvalidCommand { id: section.id });
            }
        }
        let group = Arc::new(AccordionGroup {
            mode,
            headers: sections.iter().map(|section| section.id).collect(),
        });
        let sections = sections
            .into_iter()
            .map(|section| {
                let section = bind_section(scene, widgets, section)?;
                widgets.disclosures.get_mut(&section.id).unwrap().group = Some(Arc::clone(&group));
                Ok(section)
            })
            .collect::<Result<_, WidgetError>>()?;
        Ok(Self { sections })
    }

    /// The section handles, in header navigation order.
    pub fn sections(&self) -> &[Collapsible] {
        &self.sections
    }
}

fn validate_section(
    scene: &Scene,
    widgets: &Widgets,
    section: &DisclosureSectionSpec,
) -> Result<(), WidgetError> {
    let spec = scene
        .widget_spec(section.trigger)
        .ok_or(WidgetError::UnknownNode {
            node: section.trigger,
        })?;
    if !spec.focusable {
        return Err(SceneError::NotFocusable {
            node: section.trigger,
        }
        .into());
    }
    if !spec.hit_testable {
        return Err(SceneError::NotCapturable {
            node: section.trigger,
        }
        .into());
    }
    if widgets.by_node.contains_key(&section.trigger)
        || widgets.custom.contains_key(&section.trigger)
    {
        return Err(WidgetError::DuplicateNode {
            node: section.trigger,
        });
    }
    if widgets.state(section.id).is_some() {
        return Err(ControlError::Duplicate {
            control: section.id,
        }
        .into());
    }
    if !scene.contains_node(section.content) {
        return Err(WidgetError::UnknownNode {
            node: section.content,
        });
    }
    if widgets.visibility_owned(section.content)
        || scene.in_subtree(section.content, section.trigger)
    {
        return Err(WidgetError::InvalidCommand { id: section.id });
    }
    Widgets::check_label(&section.label)
}

fn bind_section(
    scene: &mut Scene,
    widgets: &mut Widgets,
    section: DisclosureSectionSpec,
) -> Result<Collapsible, WidgetError> {
    widgets.bind_managed(
        scene,
        section.trigger,
        Widget::Control {
            id: section.id,
            spec: ControlSpec {
                kind: ControlKind::Disclosure {
                    expanded: section.expanded,
                },
                enabled: true,
            },
            label: section.label,
            skin: None,
        },
    )?;
    widgets.bind_disclosure_content(scene, section.id, section.content)?;
    Ok(Collapsible {
        id: section.id,
        handle: widgets.control_handle(scene, section.id).unwrap(),
        content: section.content,
    })
}

struct AccordionGroup {
    mode: AccordionMode,
    headers: Box<[ControlId]>,
}

pub(in crate::widgets) struct DisclosureBinding {
    pub(in crate::widgets) content: NodeId,
    group: Option<Arc<AccordionGroup>>,
}

impl DisclosureBinding {
    pub(in crate::widgets) fn standalone(content: NodeId) -> Self {
        Self {
            content,
            group: None,
        }
    }
}

impl Widgets {
    pub(in crate::widgets) fn apply_disclosure_visibility(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        expanded: bool,
    ) -> Result<(), WidgetError> {
        let Some(binding) = self.disclosures.get(&id) else {
            return Ok(());
        };
        // Check the requested endpoint before changing any peer.
        scene.set_visible(binding.content, expanded)?;
        if expanded
            && let Some(group) = binding
                .group
                .as_ref()
                .filter(|group| group.mode == AccordionMode::Single)
                .cloned()
        {
            for &peer in group.headers.iter().filter(|&&peer| peer != id) {
                if self.controls.collapse_disclosure_peer(peer) {
                    let body = self.disclosures.get(&peer).unwrap().content;
                    if scene.contains_node(body) {
                        scene.set_visible(body, false)?;
                    }
                    let header = self.control_node(peer).unwrap();
                    self.sync_control_spec(header, peer);
                    scene.invalidate_content(header);
                }
            }
        }
        Ok(())
    }

    pub(in crate::widgets) fn navigate_accordion(
        &self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
    ) -> bool {
        let Some((id, ControlKind::Disclosure { .. })) = self.enabled(node) else {
            return false;
        };
        let Some(group) = self
            .disclosures
            .get(&id)
            .and_then(|binding| binding.group.as_ref())
        else {
            return false;
        };
        let at = group
            .headers
            .iter()
            .position(|&header| header == id)
            .unwrap();
        let mut focus = |id: &ControlId| {
            self.control_node(*id)
                .is_some_and(|target| self.focus_widget(scene, Some(target)).is_ok())
        };
        match key {
            Key::Up => group.headers[..at].iter().rev().any(&mut focus),
            Key::Down => group.headers[at + 1..].iter().any(&mut focus),
            Key::Home => group.headers.iter().any(&mut focus),
            Key::End => group.headers.iter().rev().any(&mut focus),
            _ => return false,
        };
        true
    }
}

#[cfg(test)]
mod tests;
