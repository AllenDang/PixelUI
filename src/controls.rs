//! Backend-independent semantic actions for stateful controls.

use crate::node_map::NumericIndex;
use std::fmt;

/// An application-assigned key local to one `Controls` or `Widgets` registry.
/// Reusing a number in another window does not identify the first window's control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ControlId(pub u32);

/// An exclusive choice group local to one control registry. Use distinct keys
/// for independent groups in the same window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RadioGroup(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteppedValue {
    pub min: i32,
    pub max: i32,
    pub step: u32,
    pub value: i32,
}

impl SteppedValue {
    fn contains(self, value: i32) -> bool {
        self.step != 0
            && self.min <= value
            && value <= self.max
            && (i64::from(value) - i64::from(self.min)) % i64::from(self.step) == 0
    }
}

/// Pixel treatment for one command action; the action is independent of the style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    #[default]
    Secondary,
    Primary,
    Destructive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    Button(ButtonStyle),
    /// Emits `LinkRequested`; never opens a URL or runs a command itself.
    Link,
    Check {
        checked: bool,
    },
    Toggle {
        checked: bool,
    },
    Disclosure {
        expanded: bool,
    },
    Radio {
        group: RadioGroup,
        selected: bool,
    },
    /// A radio group member styled as a segment. The caller arranges contiguous nodes.
    Segment {
        group: RadioGroup,
        selected: bool,
    },
    Tab {
        group: RadioGroup,
        selected: bool,
    },
    Slider(SteppedValue),
    Stepper(SteppedValue),
}

impl ControlKind {
    pub(crate) fn choice(self) -> Option<(RadioGroup, bool)> {
        match self {
            Self::Radio { group, selected }
            | Self::Segment { group, selected }
            | Self::Tab { group, selected } => Some((group, selected)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlSpec {
    pub kind: ControlKind,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepDirection {
    Decrease,
    Increase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlAction {
    Activate,
    SetValue(i32),
    Step(StepDirection),
    SetEnabled(bool),
    SetChecked(bool),
    SetExpanded(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlChange {
    Unchanged,
    Activated,
    LinkRequested,
    Checked(bool),
    Expanded(bool),
    Selected { previous: Option<ControlId> },
    Value(i32),
    Enabled(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlError {
    Duplicate {
        control: ControlId,
    },
    Unknown {
        control: ControlId,
    },
    Disabled {
        control: ControlId,
    },
    InvalidRange {
        control: ControlId,
    },
    InvalidValue {
        control: ControlId,
        value: i32,
    },
    UnsupportedAction {
        control: ControlId,
    },
    RadioConflict {
        group: RadioGroup,
        selected: ControlId,
    },
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ControlError {}

/// A set of app-assigned control IDs. Immediate actions return typed state changes;
/// callers do not infer behavior from widget names, reflected types, or callbacks.
#[derive(Default)]
pub struct Controls {
    slots: NumericIndex,
    states: Vec<(ControlId, ControlSpec)>,
    // Controls are never reindexed: the selection records the previous
    // member's dense slot, not another ID lookup on every activation.
    selected: NumericIndex,
}

impl Controls {
    pub fn insert(&mut self, control: ControlId, spec: ControlSpec) -> Result<(), ControlError> {
        let key = u64::from(control.0);
        if self.slots.contains_key(&key) {
            return Err(ControlError::Duplicate { control });
        }
        if let ControlKind::Slider(range) | ControlKind::Stepper(range) = spec.kind
            && (!range.contains(range.value) || !range.contains(range.max))
        {
            return Err(ControlError::InvalidRange { control });
        }
        let slot = self.states.len();
        if let Some((group, true)) = spec.kind.choice() {
            let key = u64::from(group.0);
            if let Some(&selected) = self.selected.get(&key) {
                return Err(ControlError::RadioConflict {
                    group,
                    selected: self.states[selected].0,
                });
            }
            self.selected.insert(key, slot);
        }
        self.slots.insert(key, slot);
        self.states.push((control, spec));
        Ok(())
    }

    pub fn state(&self, control: ControlId) -> Option<ControlSpec> {
        let slot = self.slot(control)?;
        Some(self.states[slot].1)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn button_style(
        &mut self,
        id: ControlId,
        style: ButtonStyle,
    ) -> Result<bool, ControlError> {
        let slot = self.slot(id).ok_or(ControlError::Unknown { control: id })?;
        let ControlKind::Button(current) = &mut self.states[slot].1.kind else {
            return Err(ControlError::UnsupportedAction { control: id });
        };
        Ok(std::mem::replace(current, style) != style)
    }

    /// The selected control in this registry-local group, if any.
    pub fn choice(&self, group: RadioGroup) -> Option<ControlId> {
        self.selected
            .get(&u64::from(group.0))
            .map(|&slot| self.states[slot].0)
    }

    /// Clears the current choice, without activating any member of the group.
    pub fn clear_choice(&mut self, group: RadioGroup) -> Option<ControlId> {
        let slot = self.selected.remove(&u64::from(group.0))?;
        let (id, spec) = &mut self.states[slot];
        match &mut spec.kind {
            ControlKind::Radio { selected, .. }
            | ControlKind::Segment { selected, .. }
            | ControlKind::Tab { selected, .. } => *selected = false,
            _ => unreachable!("selection index contains only choice members"),
        }
        Some(*id)
    }

    pub(crate) fn slot(&self, control: ControlId) -> Option<usize> {
        self.slots.get(&u64::from(control.0)).copied()
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn entries(&self) -> &[(ControlId, ControlSpec)] {
        &self.states
    }

    // A disabled accordion header cannot act, but it does not keep its body
    // open when another member is expanded.
    #[cfg(feature = "widgets")]
    pub(crate) fn collapse_disclosure_peer(&mut self, control: ControlId) -> bool {
        let Some(slot) = self.slot(control) else {
            return false;
        };
        let ControlKind::Disclosure { expanded } = &mut self.states[slot].1.kind else {
            return false;
        };
        std::mem::replace(expanded, false)
    }

    pub fn apply(
        &mut self,
        control: ControlId,
        action: ControlAction,
    ) -> Result<ControlChange, ControlError> {
        let slot = self
            .slot(control)
            .ok_or(ControlError::Unknown { control })?;
        let mut spec = self.states[slot].1;
        if let ControlAction::SetEnabled(enabled) = action {
            if spec.enabled == enabled {
                return Ok(ControlChange::Unchanged);
            }
            spec.enabled = enabled;
            self.states[slot].1 = spec;
            return Ok(ControlChange::Enabled(enabled));
        }
        if !spec.enabled {
            return Err(ControlError::Disabled { control });
        }
        let change = match (&mut spec.kind, action) {
            (ControlKind::Button(_), ControlAction::Activate) => ControlChange::Activated,
            (ControlKind::Link, ControlAction::Activate) => ControlChange::LinkRequested,
            (
                ControlKind::Check { checked } | ControlKind::Toggle { checked },
                ControlAction::Activate,
            ) => {
                *checked = !*checked;
                ControlChange::Checked(*checked)
            }
            (
                ControlKind::Check { checked } | ControlKind::Toggle { checked },
                ControlAction::SetChecked(value),
            ) => {
                if std::mem::replace(checked, value) == value {
                    ControlChange::Unchanged
                } else {
                    ControlChange::Checked(value)
                }
            }
            (ControlKind::Disclosure { expanded }, ControlAction::SetExpanded(value)) => {
                if std::mem::replace(expanded, value) == value {
                    ControlChange::Unchanged
                } else {
                    ControlChange::Expanded(value)
                }
            }
            (ControlKind::Disclosure { expanded }, ControlAction::Activate) => {
                *expanded = !*expanded;
                ControlChange::Expanded(*expanded)
            }
            (
                ControlKind::Radio { group, selected }
                | ControlKind::Segment { group, selected }
                | ControlKind::Tab { group, selected },
                ControlAction::Activate,
            ) => {
                if *selected {
                    return Ok(ControlChange::Unchanged);
                }
                let previous = self.selected.insert(u64::from(group.0), slot).map(|slot| {
                    let (previous, spec) = &mut self.states[slot];
                    match &mut spec.kind {
                        ControlKind::Radio { selected, .. }
                        | ControlKind::Segment { selected, .. }
                        | ControlKind::Tab { selected, .. } => *selected = false,
                        _ => unreachable!("selection index contains only radio group members"),
                    }
                    *previous
                });
                *selected = true;
                ControlChange::Selected { previous }
            }
            (
                ControlKind::Slider(range) | ControlKind::Stepper(range),
                ControlAction::SetValue(value),
            ) => {
                if !range.contains(value) {
                    return Err(ControlError::InvalidValue { control, value });
                }
                assign(range, value)
            }
            (
                ControlKind::Slider(range) | ControlKind::Stepper(range),
                ControlAction::Step(direction),
            ) => {
                let step = i64::from(range.step);
                let step = match direction {
                    StepDirection::Decrease => -step,
                    StepDirection::Increase => step,
                };
                let value = (i64::from(range.value) + step)
                    .clamp(i64::from(range.min), i64::from(range.max))
                    as i32;
                assign(range, value)
            }
            _ => return Err(ControlError::UnsupportedAction { control }),
        };
        self.states[slot].1 = spec;
        Ok(change)
    }
}

fn assign(slider: &mut SteppedValue, value: i32) -> ControlChange {
    if slider.value == value {
        ControlChange::Unchanged
    } else {
        slider.value = value;
        ControlChange::Value(value)
    }
}

#[cfg(test)]
mod tests;
