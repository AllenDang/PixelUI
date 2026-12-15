use pixelui::controls::{
    ControlAction, ControlChange, ControlError, ControlId, ControlKind, ControlSpec, Controls,
    RadioGroup, StepDirection, SteppedValue,
};

fn main() -> Result<(), ControlError> {
    let mut controls = Controls::default();
    let button = ControlId(1);
    let check = ControlId(2);
    let left = ControlId(3);
    let right = ControlId(4);
    let slider = ControlId(5);
    let group = RadioGroup(1);
    for (id, kind) in [
        (
            button,
            ControlKind::Button(pixelui::controls::ButtonStyle::Secondary),
        ),
        (check, ControlKind::Check { checked: false }),
        (
            left,
            ControlKind::Radio {
                group,
                selected: true,
            },
        ),
        (
            right,
            ControlKind::Radio {
                group,
                selected: false,
            },
        ),
        (
            slider,
            ControlKind::Slider(SteppedValue {
                min: 0,
                max: 100,
                step: 10,
                value: 0,
            }),
        ),
    ] {
        controls.insert(
            id,
            ControlSpec {
                kind,
                enabled: true,
            },
        )?;
    }
    assert_eq!(
        controls.apply(button, ControlAction::Activate)?,
        ControlChange::Activated,
    );
    assert_eq!(
        controls.apply(check, ControlAction::Activate)?,
        ControlChange::Checked(true),
    );
    assert_eq!(
        controls.apply(right, ControlAction::Activate)?,
        ControlChange::Selected {
            previous: Some(left)
        },
    );
    assert_eq!(
        controls.apply(slider, ControlAction::Step(StepDirection::Increase))?,
        ControlChange::Value(10),
    );
    assert_eq!(
        controls.apply(slider, ControlAction::SetValue(70))?,
        ControlChange::Value(70),
    );
    assert_eq!(
        controls.apply(check, ControlAction::SetEnabled(false))?,
        ControlChange::Enabled(false),
    );
    assert!(!controls.state(check).unwrap().enabled);
    Ok(())
}
