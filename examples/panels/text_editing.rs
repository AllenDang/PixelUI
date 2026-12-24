use pixelui::desktop::{WidgetWindow, run_desktop_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, NodeSpec, RectPx, Rgba, Scene};
use pixelui::text::{TextMode, TextOptions};
use pixelui::widgets::{FontValue, TextField, TextRole, Theme, Widget, Widgets};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_desktop_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler = Box<
    dyn FnMut(
        pixelui::desktop::DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut pixelui::desktop::DesktopAccess<'_>,
    ) -> Result<(), pixelui::desktop::DesktopError>,
>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Text fields",
                [426, 190],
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
    let mut rows = Vec::new();
    for (widget, height) in [
        (
            Widget::Label {
                text: String::from("标题 / TITLE"),
            },
            24,
        ),
        (text_field(TextMode::SingleLine, "PixelUI 中文")?, 33),
        (
            Widget::Label {
                text: if root.is_some() {
                    "笔记 / Notes"
                } else {
                    "笔记 / NOTES · Tab 切换 · Ctrl/⌘ Z 撤销"
                }
                .into(),
            },
            24,
        ),
        (
            text_field(
                TextMode::MultiLine,
                "在这里输入中文。\n试试选择文字、换行、复制粘贴，再撤销。\nMixed script: café · 한국어 · 日本語",
            )?,
            100,
        ),
    ]
    .into_iter()
    .chain(root.into_iter().flat_map(|_| {
        [
            ("UI TYPE / WORLD SCRIPTS", 24),
            ("简体中文 · 繁體中文 · 日本語 · 한국어", 26),
            ("Français · Русский · Ελληνικά · Tiếng Việt", 26),
            ("العَرَبِيَّة · עִבְרִית · 123", 30),
            ("हिन्दी · ภาษาไทย · বাংলা", 30),
        ]
        .map(|(text, height)| (Widget::Label { text: text.into() }, height))
    })) {
        let editable = matches!(widget, Widget::TextField(_));
        let node = scene.insert(NodeSpec {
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
            hit_testable: editable,
            focusable: editable,
        })?;
        widgets.bind(scene, node, widget)?;
        if root.is_some() {
            widgets.set_text_role(scene, node, TextRole::Body)?;
        }
        rows.push(LayoutNode::Leaf {
            node,
            preferred: LogicalSize { width: 410, height },
        });
    }
    if root.is_some() {
        let font = widgets.mount_font_picker(
            scene,
            root,
            "Font",
            "PixelUI · café 123",
            FontValue {
                family: "Arial".into(),
                face: String::new(),
                size: 24,
            },
        )?;
        rows.push(font.layout());
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 3,
        gap: 3,
        children: &rows,
    })?;
    Ok((layout, Box::new(|_, _, _, _| Ok(()))))
}

fn text_field(mode: TextMode, value: &str) -> Result<Widget, pixelui::text::TextError> {
    let options = TextOptions {
        mode,
        ..TextOptions::default()
    };
    Ok(Widget::TextField(Box::new(TextField::new(
        options,
        value.into(),
    )?)))
}
