use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{
        CivilDate, CivilMonth, CivilTime, LocalTimeResolution, Theme, WidgetMessage, Widgets,
        resolve_local_time, time_zone_data_version,
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let zone =
        widgets.mount_time_zone_picker(&mut scene, None, "Time zone", Some("Europe/London"))?;
    let _layout = MeasuredLayout::measure(&zone.layout())?;
    let date = CivilDate::new(CivilMonth::new(2026, 10)?, 25)?;
    let time = CivilTime::new(1, 30)?;
    let event = WidgetMessage::SelectChanged { node: zone.node };
    if let WidgetMessage::SelectChanged { node } = event {
        let region = widgets.time_zone_value(&scene, node).unwrap();
        match resolve_local_time(region, date, time) {
            Some(LocalTimeResolution::Fold { earlier, later }) => assert_eq!(later - earlier, 3600),
            _ => panic!("expected a fold"),
        }
    }
    assert_eq!(time_zone_data_version(), "2026e");
    Ok(())
}

#[test]
fn compose_versioned_region_picker() {
    main().unwrap();
}
