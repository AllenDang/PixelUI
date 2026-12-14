//! The original raster-oracle fixture and a separate probe of the production widget panel.
use crate::Result;
#[cfg(feature = "shell-fixtures")]
use crate::frame::Frame;
use pixelui::{input::Input, raster::ExtentPx, scene::RectPx};

#[cfg(feature = "widget-probe")]
use pixelui::desktop::NativeWidgetFrame;

pub enum Contents {
    #[cfg(feature = "shell-fixtures")]
    Toggle(Box<Frame>),
    #[cfg(feature = "widget-probe")]
    Editor(Box<NativeWidgetFrame>),
}

impl Contents {
    pub fn logical_size(&self) -> (i32, i32) {
        match self {
            #[cfg(feature = "widget-probe")]
            Self::Editor(frame) => {
                let options = frame.options();
                (
                    options.width.min(i32::MAX as u32) as i32,
                    options.height.min(i32::MAX as u32) as i32,
                )
            }
            #[cfg(feature = "shell-fixtures")]
            Self::Toggle(_) => (crate::WIDTH, crate::HEIGHT),
        }
    }

    #[cfg(feature = "shell-fixtures")]
    pub fn toggle() -> Result<Self> {
        Ok(Self::Toggle(Box::new(Frame::new()?)))
    }

    #[cfg(all(feature = "widget-probe", feature = "shell-fixtures"))]
    pub fn editor(title: &str) -> Result<Self> {
        use crate::{HEIGHT, WIDTH, frame::rect};
        use pixelui::{
            WindowOptions,
            desktop::{SceneWindow, WidgetWindow},
            layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
            scene::{NodeSpec, Rgba, Scene},
            text::{TextMode, TextOptions},
            widgets::{TextField, Theme, Widget, Widgets},
        };

        let theme = Theme::default();
        let mut widgets = Widgets::new(theme)?;
        let mut scene = Scene::new(rect(0, 0))?;
        let mut rows = Vec::new();
        for (label, mode, height) in [
            ("TITLE", TextMode::SingleLine, 27),
            ("NOTES", TextMode::MultiLine, 38),
        ] {
            let field = TextField::new(
                TextOptions {
                    mode,
                    ..TextOptions::default()
                },
                String::new(),
            )?;
            for (widget, focus, height) in [
                (Widget::Label { text: label.into() }, false, 20),
                (Widget::TextField(Box::new(field)), true, height),
            ] {
                let node = scene.insert(NodeSpec {
                    parent: None,
                    bounds: rect(0, 0),
                    visible: true,
                    focusable: focus,
                    hit_testable: focus,
                    fill: Rgba {
                        red: 0,
                        green: 0,
                        blue: 0,
                        alpha: 0,
                    },
                })?;
                widgets.bind(&scene, node, widget)?;
                rows.push(LayoutNode::Leaf {
                    node,
                    preferred: LogicalSize {
                        width: WIDTH as u32,
                        height,
                    },
                });
            }
        }
        let layout = MeasuredLayout::measure(&LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 3,
            gap: 3,
            children: &rows,
        })?;
        let mut contents = Self::Editor(Box::new(NativeWidgetFrame::new(WidgetWindow {
            view: SceneWindow {
                options: WindowOptions {
                    title: title.into(),
                    width: WIDTH as u32,
                    height: HEIGHT as u32,
                },
                scene,
                layout: Some(layout),
                background: theme.workspace,
            },
            widgets,
        })?));
        contents.resize(WIDTH, HEIGHT, 1)?;
        Ok(contents)
    }

    pub fn resize(&mut self, width: i32, height: i32, scale: i32) -> Result<()> {
        match self {
            #[cfg(feature = "shell-fixtures")]
            Self::Toggle(frame) => frame.resize(width, height, scale),
            #[cfg(feature = "widget-probe")]
            Self::Editor(frame) => {
                if !(1..=4).contains(&scale)
                    || !(1..=4096).contains(&width.saturating_mul(scale))
                    || !(1..=4096).contains(&height.saturating_mul(scale))
                {
                    return Err("widget probe extent outside supported dimensions".into());
                }
                frame.resize(
                    ExtentPx {
                        width: (width * scale) as u32,
                        height: (height * scale) as u32,
                    },
                    f64::from(scale),
                )?;
                Ok(())
            }
        }
    }

    pub fn input(&mut self, event: Input) -> Result<()> {
        match self {
            #[cfg(feature = "shell-fixtures")]
            Self::Toggle(frame) => frame.input(event),
            #[cfg(feature = "widget-probe")]
            Self::Editor(frame) => Ok(frame.input(event, false)?),
        }
    }

    pub fn submit(
        &mut self,
        expose: Option<RectPx>,
        send: impl FnOnce(ExtentPx, &[u32], RectPx) -> Result<()>,
    ) -> Result<()> {
        match self {
            #[cfg(feature = "shell-fixtures")]
            Self::Toggle(frame) => frame.submit(expose, send),
            #[cfg(feature = "widget-probe")]
            Self::Editor(frame) => Ok(frame.submit(expose, send)?),
        }
    }

    #[cfg(feature = "widget-probe")]
    pub fn widget_mut(&mut self) -> Option<&mut NativeWidgetFrame> {
        match self {
            #[cfg(feature = "shell-fixtures")]
            Self::Toggle(_) => None,
            Self::Editor(frame) => Some(frame),
        }
    }

    #[cfg(feature = "atspi-transport")]
    pub fn toggle_fixture(&mut self) -> Result<&mut Frame> {
        match self {
            Self::Toggle(frame) => Ok(frame),
            #[cfg(feature = "widget-probe")]
            Self::Editor(_) => Err("cannot attach toggle AT-SPI fixture to a widget frame".into()),
        }
    }
}
