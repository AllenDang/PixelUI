//! Versioned performance fixture; compiled only for the separate diagnostic example.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use super::presentation::repaint_pixels;
use super::*;
use crate::{
    controls::{ControlId, ControlKind, ControlSpec, SteppedValue},
    layout::{LayoutNode, LogicalSize as LayoutSize},
    scene::NodeId,
    text::{TextMode, TextOptions},
    widgets::{Image, PixelCanvas, TextField, Theme, Widget},
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::ControlFlow,
};

const PERIOD: u64 = 120;
const FPS: u64 = 60;
const BILLION: u64 = 1_000_000_000;
const WARMUP: u64 = 5 * FPS;
const RUN_END: u64 = WARMUP + 30 * FPS;
const CHECKER: [[u8; 3]; 2] = [[63, 46, 64], [76, 59, 77]];
const FIXTURE_HASH: u64 = 0x4a5a_47d3_d850_b47c;
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
const LABELS: [&str; 20] = [
    "01 图层 Layer",
    "02 颜色 Ink",
    "03 画布 Canvas",
    "04 像素 Pixel",
    "05 网格 Grid",
    "06 缩放 Zoom",
    "07 编辑 Edit",
    "08 选择 Select",
    "09 透明 Alpha",
    "10 保存 Save",
    "11 전경 Color",
    "12 레이어 Layer",
    "13 배경 Back",
    "14 한글 Type",
    "15 값 Value",
    "16 色 Ink",
    "17 画像 Image",
    "18 表示 View",
    "19 文字 Text",
    "20 選択 Pick",
];

#[derive(Clone, Copy)]
pub enum Size {
    Hd,
    Uhd,
}

impl Size {
    fn extent(self) -> ExtentPx {
        match self {
            Self::Hd => ExtentPx {
                width: 1920,
                height: 1080,
            },
            Self::Uhd => ExtentPx {
                width: 3840,
                height: 2160,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub enum Work {
    Verify,
    Measure,
    Idle,
    /// RSS diagnostics without taking the operator's foreground window. Not Q03 evidence.
    PassiveIdle,
    PassiveMeasure,
}

fn failure(message: impl Into<String>) -> SceneAppError {
    SceneAppError::Benchmark(message.into())
}

fn texels() -> Vec<[u8; 4]> {
    (0..65536_u32)
        .map(|i| {
            // Fixed arithmetic, independent of allocator, random provider and byte order.
            let mut x = i.wrapping_add(0x5de8_9a21);
            x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
            x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
            let [r, g, b, a] = (x ^ (x >> 16)).to_le_bytes();
            let a = match a & 7 {
                0 => 0,
                1..=3 => 32 + a / 2,
                _ => 255,
            };
            [r, g, b, a]
        })
        .collect()
}

fn fixture_hash(source: &[[u8; 4]]) -> u64 {
    source.iter().fold(FNV_OFFSET, |hash, bytes| {
        (hash ^ u64::from(u32::from_le_bytes(*bytes))).wrapping_mul(FNV_PRIME)
    })
}

pub fn write_fixture(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(path, texels().as_flattened())
}

fn canvas_width(extent: ExtentPx) -> u32 {
    extent.width * 3 / 4
}

fn fixture(size: Size) -> Result<(Panel, Fixture), SceneAppError> {
    let extent = size.extent();
    let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
    let mut scene = Scene::new(viewport).map_err(SceneAppError::Scene)?;
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).map_err(SceneAppError::Widget)?;
    let source = texels();
    if fixture_hash(&source) != FIXTURE_HASH {
        return Err(failure("pinned RGBA fixture hash changed"));
    }
    let make_image = || {
        Image::new(
            ExtentPx {
                width: 256,
                height: 256,
            },
            source
                .iter()
                .map(|&[red, green, blue, alpha]| {
                    Pixel::from_straight(Rgba {
                        red,
                        green,
                        blue,
                        alpha,
                    })
                })
                .collect(),
        )
    };
    let mut insert = |widget, hit_testable, focusable, fill| {
        let node = scene
            .insert(crate::scene::NodeSpec {
                parent: None,
                bounds: viewport,
                fill,
                visible: true,
                hit_testable,
                focusable,
            })
            .map_err(SceneAppError::Scene)?;
        widgets
            .bind(&scene, node, widget)
            .map_err(SceneAppError::Widget)?;
        Ok::<_, SceneAppError>(node)
    };
    let transparent = Rgba {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 0,
    };
    let view = PixelCanvas::new(
        make_image().map_err(SceneAppError::Widget)?,
        16,
        PointPx { x: -64, y: -64 },
    )
    .map_err(SceneAppError::Widget)?;
    let canvas = insert(Widget::PixelCanvas(view), true, false, transparent)?;
    let mut leaves = Vec::with_capacity(100);
    let mut editor = None;
    let sidebar = extent.width - canvas_width(extent);
    let widths = [
        sidebar * 2 / 5,
        sidebar / 5,
        sidebar / 5,
        sidebar / 10,
        sidebar / 10,
    ];
    for (row, label) in LABELS.iter().enumerate() {
        for (col, width) in widths.into_iter().enumerate() {
            let widget = match (row, col) {
                (_, 0) => Widget::Label {
                    text: (*label).into(),
                },
                (0..=1, 1) => Widget::TextField(Box::new(
                    TextField::new(
                        TextOptions {
                            mode: if row == 0 {
                                TextMode::SingleLine
                            } else {
                                TextMode::MultiLine
                            },
                            ..TextOptions::default()
                        },
                        "中文 A".into(),
                    )
                    .map_err(|e| SceneAppError::Widget(WidgetError::Text(e)))?,
                )),
                _ => Widget::Control {
                    id: ControlId((row * 5 + col) as u32),
                    spec: ControlSpec {
                        enabled: true,
                        kind: match col {
                            1 => ControlKind::Button(crate::controls::ButtonStyle::Secondary),
                            2 => ControlKind::Slider(SteppedValue {
                                min: 0,
                                max: 20,
                                step: 1,
                                value: row as i32,
                            }),
                            _ => ControlKind::Check {
                                checked: row % 2 == col % 2,
                            },
                        },
                    },
                    label: if col == 1 {
                        "Edit".into()
                    } else {
                        String::new()
                    },
                    skin: None,
                },
            };
            let node = insert(
                widget,
                col != 0,
                col != 0,
                if col == 0 { theme.surface } else { transparent },
            )?;
            if (row, col) == (0, 1) {
                editor = Some(node);
            }
            leaves.push(LayoutNode::Leaf {
                node,
                preferred: LayoutSize {
                    width,
                    height: extent.height / 20,
                },
            });
        }
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Row {
        gap: 0,
        children: &[
            LayoutNode::Leaf {
                node: canvas,
                preferred: LayoutSize {
                    width: canvas_width(extent),
                    height: extent.height,
                },
            },
            LayoutNode::Grid {
                children: &leaves,
                columns: 5,
                gap: 0,
            },
        ],
    })
    .map_err(SceneAppError::Layout)?;
    let mut panels = widget_panels(vec![WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                width: extent.width,
                height: extent.height,
                title: format!("PixelUI pan-v1 · {}×{}", extent.width, extent.height),
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    }])?;
    Ok((
        panels.pop().unwrap(),
        Fixture {
            extent,
            canvas,
            editor: editor.unwrap(),
            source,
        },
    ))
}

struct Fixture {
    extent: ExtentPx,
    canvas: NodeId,
    editor: NodeId,
    source: Vec<[u8; 4]>,
}

fn pointer(extent: ExtentPx, id: u64) -> PointPx {
    let frame = (id % PERIOD) as i32;
    PointPx {
        x: (canvas_width(extent) / 2) as i32 - 4 * frame,
        y: (extent.height / 2) as i32 - 2 * frame,
    }
}

fn prime(panel: &mut Panel, fixture: &Fixture) -> Result<(), SceneAppError> {
    let canvas = RectPx {
        left: 0,
        top: 0,
        right: canvas_width(fixture.extent) as i32,
        bottom: fixture.extent.height as i32,
    };
    if panel.model.scene.widget_bounds(fixture.canvas) != Some(canvas)
        || panel.model.scene.paint_commands().len() != 101
    {
        return Err(failure(
            "layout does not match the pinned canvas and 100 visible widgets",
        ));
    }
    panel
        .model
        .scene
        .set_focus(Some(fixture.editor))
        .map_err(SceneAppError::Scene)?;
    panel.apply_input(Input::PointerMoved {
        position: pointer(fixture.extent, 0),
    })?;
    panel.apply_input(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    })?;
    if panel.model.scene.capture_owner() != Some(fixture.canvas) {
        return Err(failure("normal pointer route did not capture the canvas"));
    }
    Ok(())
}

// Scalar full-render oracle. No shared layout, sampler, integer blit, alpha or damage code.
fn reference(source: &[[u8; 4]], x: usize, y: usize, id: u64) -> u32 {
    let phase = (id % PERIOD) as usize;
    let sx = (x + 64 + 4 * phase) / 16;
    let sy = (y + 64 + 2 * phase) / 16;
    let checker = CHECKER[(x / 8 + y / 8) % 2];
    let [r, g, b, a] = if sx < 256 && sy < 256 {
        source[sy * 256 + sx]
    } else {
        [0; 4]
    };
    let channel = |c: u8, base: u8| -> u8 {
        let alpha = u32::from(a);
        ((u32::from(c) * alpha + 127) / 255 + (u32::from(base) * (255 - alpha) + 127) / 255) as u8
    };
    u32::from_le_bytes([
        channel(r, checker[0]),
        channel(g, checker[1]),
        channel(b, checker[2]),
        255,
    ])
}

enum OracleFrame<'a> {
    Rgba(&'a [Pixel]),
    Native {
        words: &'a [u32],
        stride: usize,
        bgra: bool,
    },
}

impl OracleFrame<'_> {
    fn sample(&self, x: usize, y: usize, width: usize, expected: u32) -> (u32, u32) {
        match self {
            Self::Rgba(pixels) => (u32::from_le_bytes(pixels[y * width + x].rgba()), expected),
            Self::Native {
                words,
                stride,
                bgra,
            } => {
                let [red, green, blue, _] = expected.to_le_bytes();
                let alpha = if *bgra { 255 } else { 0 };
                (
                    words[y * stride + x],
                    u32::from_be_bytes([alpha, red, green, blue]),
                )
            }
        }
    }
}

#[derive(Default)]
struct Oracle {
    hashes: HashSet<u64>,
    least_changed: Option<usize>,
    wrap: usize,
}

impl Oracle {
    fn compare(
        &mut self,
        fixture: &Fixture,
        id: u64,
        frame: OracleFrame<'_>,
    ) -> Result<(), SceneAppError> {
        let width = canvas_width(fixture.extent) as usize;
        let height = fixture.extent.height as usize;
        let logical_stride = fixture.extent.width as usize;
        let previous = (id + PERIOD - 1) % PERIOD;
        let mut changed = 0;
        let mut hash = FNV_OFFSET;
        for y in 0..height {
            for x in 0..width {
                let expected = reference(&fixture.source, x, y, id);
                let (actual, representation) = frame.sample(x, y, logical_stride, expected);
                if actual != representation {
                    return Err(failure(format!(
                        "state {id} pixel ({x},{y}): {actual:08x} != {representation:08x}"
                    )));
                }
                changed += usize::from(expected != reference(&fixture.source, x, y, previous));
                hash = (hash ^ u64::from(expected)).wrapping_mul(FNV_PRIME);
            }
        }
        if !self.hashes.insert(hash) || 5 * changed < width * height {
            return Err(failure(format!(
                "invalid/distinctness failure at state {id}: {changed} changes, {} unique",
                self.hashes.len()
            )));
        }
        self.least_changed = Some(self.least_changed.map_or(changed, |old| old.min(changed)));
        if id == 0 {
            self.wrap = changed;
        }
        Ok(())
    }

    fn report(&self, fixture: &Fixture, backend: &str) {
        let e = fixture.extent;
        println!(
            "oracle,{backend},{},{},{},{},{},{:016x}",
            e.width,
            e.height,
            self.hashes.len(),
            self.least_changed.unwrap(),
            self.wrap,
            fixture_hash(&fixture.source)
        );
    }
}

/// Software diagnostic only. Uses the normal retained path, not a display or a presenter.
pub fn verify_offscreen(size: Size) -> Result<(), SceneAppError> {
    let (mut panel, fixture) = fixture(size)?;
    let extent = fixture.extent;
    let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
    arrange(&mut panel, extent, 1.)?;
    panel.apply_input(Input::WindowFocused { focused: true })?;
    prime(&mut panel, &fixture)?;
    let stride = extent.width as usize;
    let mut pixels = vec![Pixel::TRANSPARENT; stride * extent.height as usize];
    let mut oracle = Oracle::default();
    for id in 0..PERIOD {
        panel.apply_input(Input::PointerMoved {
            position: pointer(extent, id),
        })?;
        let area = panel.model.scene.take_damage().unwrap_or(viewport);
        repaint_pixels(
            &mut panel.model.scene,
            &mut pixels,
            extent,
            area,
            panel.widgets.as_mut().map(|state| (state, 1.)),
        )?;
        oracle.compare(&fixture, id, OracleFrame::Rgba(&pixels))?;
    }
    oracle.report(&fixture, "offscreen");
    Ok(())
}

/// Diagnostic entry point. Normal example/binary entry points never call it.
pub fn run(size: Size, work: Work) -> Result<(), SceneAppError> {
    let (mut panel, fixture) = fixture(size)?;
    panel.benchmark = Some(Benchmark {
        fixture,
        work,
        oracle: Oracle::default(),
        stage: Stage::Verify(0),
        primed: false,
        resize_requested_for: None,
        occluded: false,
        epoch: Instant::now(),
        samples: Vec::with_capacity(1800),
        idle_presents: 0,
    });
    let mut app = App::new(vec![panel]);
    app.desktop_events = Some(Box::new(|_, _, _, _| Ok(())));
    app.run()
}

pub(super) struct Benchmark {
    fixture: Fixture,
    work: Work,
    oracle: Oracle,
    stage: Stage,
    primed: bool,
    resize_requested_for: Option<ExtentPx>,
    pub(super) occluded: bool,
    epoch: Instant,
    samples: Vec<Sample>,
    idle_presents: u64,
}

#[derive(Clone, Copy)]
enum Stage {
    Verify(u64),
    Timed { origin: Instant, last: Option<u64> },
    IdleWarmup(Instant),
    Idle(Instant),
    Done,
}

#[derive(Clone, Copy)]
pub(super) struct Frame {
    id: u64,
    begin: Instant,
    ready: Instant,
    verify: bool,
}

struct Sample {
    frame: Frame,
    raster: Duration,
    copy: Duration,
    present_begin: Instant,
    returned: Instant,
}

fn deadline(origin: Instant, id: u64) -> Instant {
    origin + Duration::from_nanos(id * BILLION / FPS)
}

fn latest(origin: Instant, now: Instant) -> u64 {
    (((now.duration_since(origin).as_nanos() + 1) * u128::from(FPS) - 1) / u128::from(BILLION))
        as u64
}

impl Benchmark {
    pub(super) fn attributes(
        &self,
        attributes: winit::window::WindowAttributes,
        event_loop: &ActiveEventLoop,
    ) -> winit::window::WindowAttributes {
        let e = self.fixture.extent;
        let mut attributes = attributes
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(e.width, e.height));
        if self.passive() {
            attributes = attributes
                .with_active(false)
                .with_window_level(winit::window::WindowLevel::AlwaysOnBottom);
        }
        if let Some(monitor) = event_loop.primary_monitor() {
            let size = monitor.size();
            let p = monitor.position();
            attributes = attributes.with_position(PhysicalPosition::new(
                p.x + (size.width.saturating_sub(e.width) / 2) as i32,
                p.y + (size.height.saturating_sub(e.height) / 2) as i32,
            ));
        }
        attributes
    }

    pub(super) fn passive(&self) -> bool {
        matches!(self.work, Work::PassiveIdle | Work::PassiveMeasure)
    }

    fn validate_window(&self, window: &Window, extent: ExtentPx) -> Result<(), SceneAppError> {
        // Check capacity even while the compositor is negotiating the exact physical size.
        if let Some(monitor) = window.current_monitor() {
            let size = monitor.size();
            if size.width < extent.width || size.height < extent.height {
                return Err(failure(format!(
                    "monitor {}×{} cannot show the complete {}×{} client",
                    size.width, size.height, extent.width, extent.height
                )));
            }
            if monitor
                .refresh_rate_millihertz()
                .is_some_and(|rate| rate < 60_000)
            {
                return Err(failure("the current monitor advertises less than 60 Hz"));
            }
        } else {
            return Err(failure("no monitor associated with the native window"));
        }
        Ok(())
    }

    pub(super) fn compare_presented(
        &mut self,
        frame: Option<Frame>,
        words: &[u32],
        stride: usize,
        bgra: bool,
    ) -> Result<(), SceneAppError> {
        if let Some(frame) = frame.filter(|frame| frame.verify) {
            self.oracle.compare(
                &self.fixture,
                frame.id,
                OracleFrame::Native {
                    words,
                    stride,
                    bgra,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn submitted(
        &mut self,
        frame: Option<Frame>,
        raster: Duration,
        copy: Duration,
        present_begin: Instant,
        returned: Instant,
    ) {
        match (self.stage, frame) {
            (Stage::Verify(next), Some(frame)) => {
                self.stage = Stage::Verify(next + 1);
                debug_assert_eq!(next, frame.id);
            }
            (Stage::Timed { origin, last }, Some(frame)) => {
                debug_assert!(last.is_none_or(|id| frame.id > id));
                self.stage = Stage::Timed {
                    origin,
                    last: Some(frame.id),
                };
                if frame.id >= WARMUP && returned <= deadline(origin, RUN_END) {
                    self.samples.push(Sample {
                        frame,
                        raster,
                        copy,
                        present_begin,
                        returned,
                    });
                }
            }
            (Stage::Idle(_), _) => self.idle_presents += 1,
            _ => {}
        }
    }

    fn publish(&self) {
        for sample in &self.samples {
            println!(
                "frame,{},{},{},{},{},{},{}",
                sample.frame.id,
                self.ns(sample.frame.ready),
                self.ns(sample.frame.begin),
                sample.raster.as_nanos(),
                sample.copy.as_nanos(),
                self.ns(sample.present_begin),
                self.ns(sample.returned)
            );
        }
    }

    fn ns(&self, instant: Instant) -> u128 {
        instant.duration_since(self.epoch).as_nanos()
    }
}

pub(super) fn arrange(
    panel: &mut Panel,
    extent: ExtentPx,
    scale: f64,
) -> Result<(), SceneAppError> {
    let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
    let scale = Scale::new(scale).map_err(SceneAppError::Layout)?;
    if panel.arrangement == Some((extent, scale)) {
        return Ok(());
    }
    let layout = panel.model.layout.as_ref().expect("benchmark layout");
    let logical = scale.logical_size(extent).map_err(SceneAppError::Layout)?;
    let placements = layout
        .arrange(logical, scale)
        .map_err(SceneAppError::Layout)?;
    panel
        .model
        .scene
        .apply_arrangement(viewport, placements.iter().map(|p| (p.node, p.bounds)))
        .map_err(SceneAppError::Scene)?;
    panel.arrangement = Some((extent, scale));
    Ok(())
}

pub(super) fn before_frame(
    panel: &mut Panel,
    extent: ExtentPx,
) -> Result<Option<Frame>, SceneAppError> {
    let Some(mut bench) = panel.benchmark.take() else {
        return Ok(None);
    };
    let result = (|| {
        let window = panel.native.as_ref().unwrap().window();
        if !bench.primed {
            let requested = bench.fixture.extent;
            bench.validate_window(window, requested)?;
            if extent != requested {
                if bench.resize_requested_for != Some(extent) {
                    bench.resize_requested_for = Some(extent);
                    let _ = window
                        .request_inner_size(PhysicalSize::new(requested.width, requested.height));
                    window.request_redraw();
                }
                return Ok(None);
            }
            if !bench.passive() && (!panel.input.focused() || !window.has_focus() || bench.occluded)
            {
                return Ok(None);
            }
            let monitor = window.current_monitor().unwrap();
            println!(
                "native,{},{},{},{:?},{:?}",
                extent.width,
                extent.height,
                window.scale_factor(),
                monitor.refresh_rate_millihertz(),
                monitor.name()
            );
            if bench.passive() && !panel.input.focused() {
                panel.apply_input(Input::WindowFocused { focused: true })?;
            }
            prime(panel, &bench.fixture)?;
            bench.primed = true;
        } else if extent != bench.fixture.extent
            || (!bench.passive() && (bench.occluded || !window.has_focus()))
        {
            return Err(failure(
                "the native diagnostic window was obscured, resized, or lost focus",
            ));
        }
        let begin = Instant::now();
        let frame = match bench.stage {
            Stage::Verify(id) if id < PERIOD => Frame {
                id,
                begin,
                ready: begin,
                verify: true,
            },
            Stage::Timed { origin, last } if begin >= origin => {
                let id = latest(origin, begin);
                if id >= RUN_END || last.is_some_and(|last| id <= last) {
                    return Ok(None);
                }
                if last.is_some_and(|last| id % PERIOD == last % PERIOD) {
                    return Err(failure(
                        "a stalled submit would repeat the previous visual state",
                    ));
                }
                Frame {
                    id,
                    begin,
                    ready: deadline(origin, id),
                    verify: false,
                }
            }
            _ => return Ok(None),
        };
        if panel.model.scene.capture_owner() != Some(bench.fixture.canvas) {
            return Err(failure("benchmark drag lost native-window input capture"));
        }
        panel.apply_input(Input::PointerMoved {
            position: pointer(extent, frame.id),
        })?;
        Ok(Some(frame))
    })();
    panel.benchmark = Some(bench);
    result
}

// Request the normal RedrawRequested at wakeup, before winit drains its redraw queue.
// Some backends drain redraws just before AboutToWait, so requesting there can defer a frame.
pub(super) fn on_wake(panel: &Panel) {
    if let (Some(bench), Some(surface)) = (&panel.benchmark, &panel.native)
        && let Stage::Timed { origin, last } = bench.stage
    {
        let now = Instant::now();
        if now >= deadline(origin, last.map_or(0, |id| id + 1)) && now < deadline(origin, RUN_END) {
            surface.window().request_redraw();
        }
    }
}

pub(super) fn about_to_wait(
    panel: &mut Panel,
    event_loop: &ActiveEventLoop,
) -> Result<(), SceneAppError> {
    if panel.benchmark.as_ref().is_some_and(|bench| {
        matches!(bench.stage, Stage::Verify(PERIOD))
            && matches!(bench.work, Work::Idle | Work::PassiveIdle)
    }) {
        panel.apply_input(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        })?;
    }
    let Some(bench) = &mut panel.benchmark else {
        return Ok(());
    };
    let Some(surface) = &panel.native else {
        return Ok(());
    };
    let window = surface.window();
    let now = Instant::now();
    let wait = |target: Instant| {
        // Preserve the guest Wayland queue's independent wake deadline, if any.
        let target = match event_loop.control_flow() {
            ControlFlow::WaitUntil(other) => target.min(other),
            _ => target,
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(target));
    };
    if !bench.primed {
        let extent = window.inner_size();
        let requested = bench.fixture.extent;
        if (bench.passive() || (panel.input.focused() && !bench.occluded))
            && (extent.width, extent.height) == (requested.width, requested.height)
        {
            window.request_redraw();
        }
        if now.duration_since(bench.epoch) > Duration::from_secs(10) {
            return Err(failure(format!(
                "never acquired a visible focused {requested:?} client; actual size {extent:?}"
            )));
        }
        wait(bench.epoch + Duration::from_secs(11));
        return Ok(());
    }
    if !bench.passive() && (bench.occluded || !window.has_focus()) {
        return Err(failure("benchmark window lost focus or was obscured"));
    }
    if let Stage::Verify(id) = bench.stage {
        if id < PERIOD {
            window.request_redraw();
            return Ok(());
        }
        bench.oracle.report(
            &bench.fixture,
            if bench.passive() {
                "native-passive"
            } else {
                "native"
            },
        );
        bench.stage = match bench.work {
            Work::Verify => Stage::Done,
            Work::Measure | Work::PassiveMeasure => {
                println!(
                    "measure,{},{},{}",
                    bench.ns(now),
                    bench.ns(deadline(now, WARMUP)),
                    bench.ns(deadline(now, RUN_END))
                );
                Stage::Timed {
                    origin: now,
                    last: None,
                }
            }
            Work::Idle | Work::PassiveIdle => Stage::IdleWarmup(now + Duration::from_secs(5)),
        };
    }
    match bench.stage {
        Stage::Timed { origin, last } => {
            let end = deadline(origin, RUN_END);
            if now >= end {
                bench.publish();
                bench.stage = Stage::Done;
            } else {
                let target = deadline(origin, last.map_or(0, |id| id + 1)).min(end);
                if target <= now {
                    window.request_redraw();
                    wait(end);
                } else {
                    wait(target);
                }
            }
        }
        Stage::IdleWarmup(end) => {
            if now >= end {
                println!("idle_start,{}", bench.ns(now));
                bench.stage = Stage::Idle(now);
                wait(now + Duration::from_secs(60));
            } else {
                wait(end);
            }
        }
        Stage::Idle(origin) => {
            let end = origin + Duration::from_secs(60);
            if now >= end {
                println!(
                    "idle_end,{},{},{}",
                    bench.ns(now),
                    now.duration_since(origin).as_nanos(),
                    bench.idle_presents
                );
                bench.stage = Stage::Done;
            } else {
                wait(end);
            }
        }
        _ => {}
    }
    if matches!(bench.stage, Stage::Done) {
        println!("done");
        event_loop.exit();
    }
    Ok(())
}

#[cfg(test)]
mod tests;
