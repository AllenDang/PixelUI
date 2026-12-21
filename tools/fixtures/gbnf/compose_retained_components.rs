use pixelui::{
    controls::ControlId,
    layout::MeasuredLayout,
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{
        CivilDate, CivilMonth, DateSpan, List, ListRow, PickerSpec, PickerValue, RowKey, Theme,
        Weekday, Widget, WidgetError, WidgetMessage, Widgets,
        components::{
            disclosure::{Accordion, AccordionMode, DisclosureSectionSpec},
            rich_text::{RichText, TextRun},
            toast::ToastSpec,
        },
    },
};

fn node(scene: &mut Scene, interactive: bool) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent: None,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 180,
            bottom: 30,
        },
        hit_testable: interactive,
        focusable: interactive,
        visible: true,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    })?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 480,
        bottom: 320,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let first = node(&mut scene, true)?;
    let second = node(&mut scene, true)?;
    let first_body = node(&mut scene, false)?;
    let second_body = node(&mut scene, false)?;
    RichText::new([TextRun::new("Details ").bold(), TextRun::new("go here.")])?.bind(
        &mut widgets,
        &mut scene,
        second_body,
    )?;
    let accordion = Accordion::bind(
        &mut scene,
        &mut widgets,
        AccordionMode::Single,
        vec![
            DisclosureSectionSpec {
                id: ControlId(1),
                trigger: first,
                content: first_body,
                label: "Overview".into(),
                expanded: true,
            },
            DisclosureSectionSpec {
                id: ControlId(2),
                trigger: second,
                content: second_body,
                label: "Details".into(),
                expanded: false,
            },
        ],
    )?;
    accordion.sections()[1].set_expanded(&mut scene, &mut widgets, true)?;
    assert_eq!(
        accordion.sections()[0].expanded(&scene, &widgets),
        Some(false)
    );

    let month = CivilMonth::new(2026, 6)?;
    let span = DateSpan {
        start: CivilDate::new(month, 2)?,
        end: CivilDate::new(month, 6)?,
    };
    let picker = widgets.mount_picker(
        &mut scene,
        None,
        PickerSpec::CalendarRange {
            value: Some(span),
            initial_month: month,
            min: None,
            max: None,
            disabled_dates: &[],
            disabled_weekdays: &[Weekday::Sunday],
            week_start: Weekday::Monday,
        },
    )?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(Some(span)))
    );

    let list = node(&mut scene, true)?;
    widgets.bind_managed(
        &scene,
        list,
        Widget::List(
            List::from_rows(
                18,
                vec![
                    ListRow::item(RowKey(1), "Ink"),
                    ListRow::item(RowKey(2), "Color"),
                ],
            )?
            .with_reordering()?,
        ),
    )?;
    assert_eq!(
        widgets.move_list_row(&mut scene, list, RowKey(2), Some(RowKey(1)))?,
        Some(WidgetMessage::ListReordered {
            node: list,
            row: RowKey(2),
            before: Some(RowKey(1))
        })
    );
    let toast = widgets.show_toast(&mut scene, ToastSpec::new("Layer updated").persistent())?;
    assert!(widgets.close_toast(&mut scene, toast));
    Ok(())
}

#[test]
fn compose_retained_components() {
    main().unwrap();
}
