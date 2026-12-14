use super::*;

fn add(controls: &mut Controls, id: u32, kind: ControlKind) -> ControlId {
    let id = ControlId(id);
    controls
        .insert(
            id,
            ControlSpec {
                kind,
                enabled: true,
            },
        )
        .unwrap();
    id
}

#[test]
fn activation_is_typed_and_disabled_controls_do_not_change() {
    let mut controls = Controls::default();
    let button = add(
        &mut controls,
        1,
        ControlKind::Button(ButtonStyle::Destructive),
    );
    let check = add(&mut controls, 2, ControlKind::Check { checked: false });
    let link = add(&mut controls, 3, ControlKind::Link);
    assert_eq!(
        controls.apply(link, ControlAction::Activate),
        Ok(ControlChange::LinkRequested)
    );
    controls
        .apply(link, ControlAction::SetEnabled(false))
        .unwrap();
    assert_eq!(
        controls.apply(link, ControlAction::Activate),
        Err(ControlError::Disabled { control: link })
    );
    assert_eq!(
        controls.apply(button, ControlAction::Activate),
        Ok(ControlChange::Activated)
    );
    assert_eq!(
        controls.apply(check, ControlAction::Activate),
        Ok(ControlChange::Checked(true))
    );
    assert_eq!(
        controls.apply(check, ControlAction::SetEnabled(false)),
        Ok(ControlChange::Enabled(false))
    );
    assert_eq!(
        controls.apply(check, ControlAction::Activate),
        Err(ControlError::Disabled { control: check })
    );
    assert_eq!(
        controls.state(check).unwrap().kind,
        ControlKind::Check { checked: true }
    );
    assert_eq!(
        controls.apply(button, ControlAction::SetValue(5)),
        Err(ControlError::UnsupportedAction { control: button })
    );
}

#[test]
fn radios_remain_exclusive_and_only_modify_the_target_group() {
    let mut controls = Controls::default();
    let group = RadioGroup(1);
    let first = add(
        &mut controls,
        1,
        ControlKind::Radio {
            group,
            selected: true,
        },
    );
    let next = add(
        &mut controls,
        2,
        ControlKind::Radio {
            group,
            selected: false,
        },
    );
    let other = add(
        &mut controls,
        3,
        ControlKind::Radio {
            group: RadioGroup(2),
            selected: true,
        },
    );
    assert_eq!(
        controls.insert(
            ControlId(4),
            ControlSpec {
                enabled: true,
                kind: ControlKind::Radio {
                    group,
                    selected: true
                }
            }
        ),
        Err(ControlError::RadioConflict {
            group,
            selected: first
        })
    );
    assert_eq!(controls.state(ControlId(4)), None);
    assert_eq!(
        controls.apply(next, ControlAction::Activate),
        Ok(ControlChange::Selected {
            previous: Some(first)
        })
    );
    assert_eq!(
        controls.state(first).unwrap().kind,
        ControlKind::Radio {
            group,
            selected: false
        }
    );
    assert_eq!(
        controls.state(other).unwrap().kind,
        ControlKind::Radio {
            group: RadioGroup(2),
            selected: true
        }
    );
    assert_eq!(
        controls.apply(next, ControlAction::Activate),
        Ok(ControlChange::Unchanged)
    );
}

#[test]
fn sparse_out_of_order_ids_keep_radio_slots_valid_after_growth() {
    let mut controls = Controls::default();
    let group = RadioGroup(u32::MAX);
    let first = add(
        &mut controls,
        u32::MAX,
        ControlKind::Radio {
            group,
            selected: true,
        },
    );
    let next = add(
        &mut controls,
        0,
        ControlKind::Segment {
            group,
            selected: false,
        },
    );
    for index in (1..=8_192).rev() {
        add(
            &mut controls,
            index << 16,
            ControlKind::Check { checked: false },
        );
    }
    assert_eq!(
        controls.apply(next, ControlAction::Activate),
        Ok(ControlChange::Selected {
            previous: Some(first)
        })
    );
    assert_eq!(
        controls.state(first).unwrap().kind.choice(),
        Some((group, false))
    );
    assert_eq!(
        controls.apply(first, ControlAction::Activate),
        Ok(ControlChange::Selected {
            previous: Some(next)
        })
    );
    assert_eq!(
        controls.state(next).unwrap().kind.choice(),
        Some((group, false))
    );
    assert_eq!(controls.state(ControlId(1)), None);
}

#[test]
fn slider_validates_steps_and_extreme_bounds_without_overflow() {
    let mut controls = Controls::default();
    let slider = add(
        &mut controls,
        1,
        ControlKind::Slider(SteppedValue {
            min: -10,
            max: 10,
            step: 5,
            value: -5,
        }),
    );
    assert_eq!(
        controls.apply(slider, ControlAction::SetValue(6)),
        Err(ControlError::InvalidValue {
            control: slider,
            value: 6
        })
    );
    assert_eq!(
        controls.apply(slider, ControlAction::Step(StepDirection::Increase)),
        Ok(ControlChange::Value(0))
    );
    assert_eq!(
        controls.apply(slider, ControlAction::SetValue(10)),
        Ok(ControlChange::Value(10))
    );
    assert_eq!(
        controls.apply(slider, ControlAction::Step(StepDirection::Increase)),
        Ok(ControlChange::Unchanged)
    );
    let id = ControlId(3);
    assert_eq!(
        controls.insert(
            id,
            ControlSpec {
                enabled: true,
                kind: ControlKind::Slider(SteppedValue {
                    min: 0,
                    max: 9,
                    step: 5,
                    value: 0
                })
            }
        ),
        Err(ControlError::InvalidRange { control: id })
    );
    let large = add(
        &mut controls,
        2,
        ControlKind::Stepper(SteppedValue {
            min: i32::MIN,
            max: i32::MAX,
            step: u32::MAX,
            value: i32::MIN,
        }),
    );
    assert_eq!(
        controls.apply(large, ControlAction::Step(StepDirection::Increase)),
        Ok(ControlChange::Value(i32::MAX))
    );
    assert_eq!(
        controls.apply(large, ControlAction::Step(StepDirection::Decrease)),
        Ok(ControlChange::Value(i32::MIN))
    );
}
