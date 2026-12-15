use pixelui::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    raster::{ExtentPx, Pixel},
    scene::{NodeId, NodeSpec, PointPx, RectPx, Rgba, Scene, SceneError},
    widgets::{
        CivilDate, CivilMonth, CivilTime, ColorChange, ColorChannel, ColorDraft, ColorEdit,
        DialogOutcome, Image, OverlayKind, OverlayPlacement, PixelCanvas, Texel, Theme, Weekday,
        Widget, Widgets,
    },
};
use std::error::Error;

const VIEWPORT: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 280,
    bottom: 180,
};
const INK: Rgba = Rgba {
    red: 128,
    green: 32,
    blue: 16,
    alpha: 255,
};

fn node(
    scene: &mut Scene,
    parent: Option<NodeId>,
    visible: bool,
    interactive: bool,
) -> Result<NodeId, SceneError> {
    scene.insert(NodeSpec {
        parent,
        visible,
        bounds: VIEWPORT,
        hit_testable: interactive,
        focusable: interactive,
        fill: Rgba { alpha: 0, ..INK },
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let month = CivilMonth::new(2024, 2)?;
    assert!(
        month
            .cells(Weekday::Monday)
            .contains(&Some(CivilDate::new(month, 29)?))
    );
    assert_eq!(
        CivilTime::new(23, 55)?.add_minutes(10),
        (1, CivilTime::new(0, 5)?)
    );

    let mut scene = Scene::new(VIEWPORT)?;
    let mut widgets = Widgets::new(Theme::default())?;
    let mut draft = ColorDraft::new(INK);
    let preview = node(&mut scene, None, true, false)?;
    widgets.bind_managed(
        &scene,
        preview,
        Widget::Swatch {
            label: "Palette".into(),
            color: INK,
        },
    )?;
    let ColorChange::Preview(changed) = draft.apply(ColorEdit::SetChannel {
        channel: ColorChannel::Blue,
        value: 200,
    }) else {
        panic!("editing should preview, not commit");
    };
    widgets.set_swatch(&mut scene, preview, changed)?;
    assert_ne!(changed, INK);
    let ColorChange::Cancelled(cancelled) = draft.apply(ColorEdit::Cancel) else {
        panic!("cancel should restore the saved color");
    };
    widgets.set_swatch(&mut scene, preview, cancelled)?;
    assert_eq!(cancelled, INK);

    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![Pixel::from_straight(INK); 2],
    )?;
    let canvas = PixelCanvas::new(image, 4, PointPx { x: 12, y: 8 })?;
    assert_eq!(
        canvas.hit_texel(VIEWPORT, PointPx { x: 17, y: 9 }),
        Some(Texel { x: 1, y: 0 })
    );
    let opener = node(&mut scene, None, true, true)?;
    widgets.bind_managed(&scene, opener, Widget::PixelCanvas(canvas))?;
    widgets.focus_widget(&mut scene, Some(opener))?;

    let sheet = node(&mut scene, None, false, false)?;
    widgets.bind_managed(&scene, sheet, Widget::Overlay(OverlayKind::Sheet))?;
    let cancel = node(&mut scene, Some(sheet), true, true)?;
    widgets.bind_managed(
        &scene,
        cancel,
        Widget::Control {
            id: ControlId(1),
            label: "Cancel".into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Secondary),
                enabled: true,
            },
        },
    )?;
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: cancel,
        preferred: LogicalSize {
            width: 120,
            height: 28,
        },
    })?;
    widgets.layout_overlay(&scene, sheet, OverlayPlacement::Sheet, layout)?;
    widgets.bind_dialog_button(&scene, sheet, cancel, DialogOutcome::Cancelled)?;
    widgets.open_overlay(&mut scene, sheet)?;
    assert_eq!(scene.focus(), Some(cancel));
    widgets.close_overlay(&mut scene, sheet)?;
    assert_eq!(scene.focus(), Some(opener));
    Ok(())
}

#[test]
fn preview_cancel_and_sheet_restore_owner() {
    main().unwrap();
}
