use super::*;

fn activate(scene: &mut Scene, widgets: &mut Widgets, node: NodeId) -> Option<WidgetMessage> {
    let event = widgets.activate(scene, node).unwrap().unwrap();
    widgets.control_message(scene, event).unwrap()
}

#[test]
fn popup_date_reselects_and_removing_the_anchor_retires_the_scope() {
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 450,
        bottom: 430,
    };
    let mut scene = Scene::new(viewport).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let date = CivilDate::new(CivilMonth::new(2028, 2).unwrap(), 29).unwrap();
    let picker = widgets
        .mount_picker_popup(
            &mut scene,
            None,
            "Date",
            PickerSpec::Date {
                value: date,
                week_start: Weekday::Monday,
            },
        )
        .unwrap();
    let editor = widgets.picker_editor(picker.node);
    let popup = widgets.picker_popover(editor).unwrap().popup;
    let bounds = RectPx {
        left: 20,
        top: 20,
        right: 185,
        bottom: 50,
    };
    scene.set_bounds(picker.node, bounds).unwrap();
    assert!(scene.widget_clip(popup).is_none());
    assert_eq!(activate(&mut scene, &mut widgets, picker.node), None);
    assert_eq!(scene.modal_root(), Some(popup));
    assert_eq!(scene.widget_bounds(popup).unwrap().top, bounds.bottom);
    let selected = scene.focus().unwrap();
    assert!(widgets.picker_popup_selected_day(&scene, selected));
    assert_eq!(activate(&mut scene, &mut widgets, selected), None);
    assert_eq!(scene.modal_root(), None);
    assert_eq!(scene.focus(), Some(picker.node));
    activate(&mut scene, &mut widgets, picker.node);
    scene.remove(picker.node).unwrap();
    widgets.reflow_overlays(&mut scene, 1.).unwrap();
    assert!(!scene.contains_node(popup));
    assert!(!scene.contains_node(editor));
    assert_eq!(scene.modal_root(), None);
    assert_eq!(widgets.picker_value(&scene, picker.node), None);
    widgets.verify_nodes(&scene).unwrap();
}

#[test]
fn short_popup_keeps_its_footer_fixed_and_reopens_at_the_top() {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 320,
        bottom: 175,
    })
    .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let color = Rgba {
        red: 40,
        green: 60,
        blue: 80,
        alpha: 255,
    };
    let picker = widgets
        .mount_picker_popup(
            &mut scene,
            None,
            "Color",
            PickerSpec::Color {
                value: color,
                palette: &[],
            },
        )
        .unwrap();
    let editor = widgets.picker_editor(picker.node);
    let entry = widgets.picker_popover(editor).unwrap();
    let (scroll, popup, [apply, cancel]) = (entry.scroll, entry.popup, entry.actions.unwrap());
    let bounds = RectPx {
        left: 10,
        top: 135,
        right: 160,
        bottom: 162,
    };
    scene.set_bounds(picker.node, bounds).unwrap();
    activate(&mut scene, &mut widgets, picker.node);
    let body = scene.widget_clip(scroll).unwrap();
    let apply_start = scene.widget_clip(apply).unwrap();
    let cancel_start = scene.widget_clip(cancel).unwrap();
    assert_eq!(scene.widget_bounds(popup).unwrap().bottom, bounds.top);
    assert_eq!(apply_start.bottom - apply_start.top, 29);
    assert!(body.bottom < apply_start.top);
    let edited = Rgba { red: 200, ..color };
    widgets
        .preview_picker_color(&mut scene, picker.node, edited)
        .unwrap();
    assert!(
        widgets
            .set_scroll_area_offset(&mut scene, scroll, ScrollOffsetPx { x: 0, y: 1000 })
            .unwrap()
    );
    widgets.reflow_overlays(&mut scene, 1.).unwrap();
    assert_eq!(scene.widget_clip(apply), Some(apply_start));
    assert_eq!(scene.widget_clip(cancel), Some(cancel_start));
    assert_eq!(
        activate(&mut scene, &mut widgets, cancel),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::Color(ColorChange::Cancelled(color)),
        })
    );
    assert_eq!(scene.focus(), Some(picker.node));
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(color))
    );
    activate(&mut scene, &mut widgets, picker.node);
    assert_eq!(
        widgets.scroll_area_offset(&scene, scroll),
        Some(ScrollOffsetPx { x: 0, y: 0 })
    );
}
