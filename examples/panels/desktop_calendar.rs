use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, NodeSpec, RectPx, Rgba, Scene};
use pixelui::widgets::{
    CivilDate, CivilMonth, CivilTime, PickerChange, PickerSpec, TextRole, Theme, Weekday, Widget,
    WidgetError, WidgetMessage, Widgets,
};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler =
    Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Calendar",
                [316, 309],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        handler,
    ))
}

pub fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, DemoHandler), Box<dyn std::error::Error>> {
    let mut date = CivilDate::new(CivilMonth::new(2026, 12)?, 15)?;
    let mut time = CivilTime::new(9, 0)?;
    let calendar = widgets.mount_picker(
        scene,
        root,
        PickerSpec::Date {
            value: date,
            week_start: Weekday::Monday,
        },
    )?;
    let clock = widgets.mount_picker(scene, root, PickerSpec::Time(time))?;
    let readout = scene.insert(NodeSpec {
        parent: root,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: false,
        focusable: false,
    })?;
    let compact = root.is_some();
    widgets.bind_managed(
        scene,
        readout,
        Widget::Label {
            text: display(date, time, compact),
        },
    )?;
    widgets.set_text_role(scene, readout, TextRole::Hint)?;
    let rows = [
        calendar.layout(),
        clock.layout(),
        LayoutNode::Leaf {
            node: readout,
            preferred: LogicalSize {
                width: 216,
                height: if compact { 22 } else { 30 },
            },
        },
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children: &rows,
        gap: 3,
        stretch_child: 0,
    })?;
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            match message {
                WidgetMessage::PickerChanged {
                    node,
                    change: PickerChange::Date(value),
                } if node == calendar.node => date = value,
                WidgetMessage::PickerChanged {
                    node,
                    change: PickerChange::Time(value),
                } if node == clock.node => time = value,
                _ => return Ok(()),
            }
            widgets.set_label(scene, readout, display(date, time, compact))
        }),
    ))
}

fn display(date: CivilDate, time: CivilTime, compact: bool) -> String {
    format!(
        "{}{:04}-{:02}-{:02} {:02}:{:02}",
        if compact { "" } else { "Selected " },
        date.month().year(),
        date.month().month(),
        date.day(),
        time.hour(),
        time.minute()
    )
}
