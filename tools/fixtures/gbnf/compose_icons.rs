use pixelui::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    scene::{NodeSpec, RectPx, Rgba, Scene},
    widgets::{BUILTIN_ICONS, Icon, IconStyle, List, ListRow, RowKey, Theme, Widget, Widgets},
};

const SPARK: Icon = match Icon::from_pattern(&["..#..", ".###.", "#####", ".###.", "..#.."]) {
    Some(icon) => icon,
    None => panic!("invalid icon"),
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 300,
        bottom: 80,
    };
    let mut scene = Scene::new(bounds)?;
    let mut widgets = Widgets::new(Theme::default())?;
    let button = scene.insert(NodeSpec {
        parent: None,
        bounds,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    })?;
    widgets.bind_managed(
        &scene,
        button,
        Widget::Control {
            id: ControlId(1),
            label: "Save".into(),
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Button(ButtonStyle::Secondary),
            },
            skin: None,
        },
    )?;
    widgets.set_icon(
        &mut scene,
        button,
        Some(IconStyle {
            icon: Icon::named("save").unwrap(),
            side: 16,
            tint: None,
        }),
    )?;
    let list = scene.insert(NodeSpec {
        parent: None,
        bounds,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    })?;
    widgets.bind_managed(
        &scene,
        list,
        Widget::List(List::from_rows(
            24,
            vec![ListRow::item(RowKey(7), "Favorites")],
        )?),
    )?;
    widgets.set_item_icon(
        &mut scene,
        list,
        RowKey(7),
        Some(IconStyle {
            icon: SPARK,
            side: 16,
            tint: Some(Rgba {
                red: 244,
                green: 176,
                blue: 128,
                alpha: 255,
            }),
        }),
    )?;
    assert!(BUILTIN_ICONS.len() >= 40);
    assert_eq!(std::mem::size_of::<Icon>(), 32);
    widgets.set_icon(&mut scene, button, None)?;
    Ok(())
}

#[test]
fn compose_builtin_and_custom_icons() {
    main().unwrap();
}
