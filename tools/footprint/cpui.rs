//! CPUI peer built against the local checkout, without editing it.

mod workload;

use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use cpui::{App, Appearance, Options, Ui};
use workload::{Case, HEIGHT, INPUT, LABEL, WIDTH};

struct Probe {
    case: Case,
    input: String,
    clicks: u64,
    ticks: Option<Arc<AtomicU64>>,
    geometry: Option<(u32, u32, f32)>,
    at: (f32, f32),
}

impl App for Probe {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let scale = ui.scale_factor();
        let geometry = (
            (width * scale).round() as u32,
            (height * scale).round() as u32,
            scale,
        );
        // On a mixed-DPI desktop AppKit may constrain initial placement to the main screen.
        if self.geometry.is_none() && scale != 2.0 {
            ui.set_window_position(self.at.0, self.at.1);
        }
        if self.geometry != Some(geometry) {
            self.geometry = Some(geometry);
            eprintln!("probe geometry {} {} {scale}", geometry.0, geometry.1);
        }
        if self.case == Case::Blank {
            return;
        }
        if self.case == Case::Redraw && self.ticks.is_none() {
            let ticks = Arc::new(AtomicU64::new(0));
            self.ticks = Some(Arc::clone(&ticks));
            let wake = ui.waker();
            workload::drive(move |value| {
                ticks.store(value, Ordering::Relaxed);
                wake.wake();
                true
            });
        }
        let count = self.clicks + self.ticks.as_ref().map_or(0, |n| n.load(Ordering::Relaxed));
        ui.column().p(24).gap(10).children(|ui| {
            ui.text(LABEL);
            if ui
                .button(format_args!("Count {count:06}"))
                .w(136)
                .primary()
                .clicked()
            {
                self.clicks += 1;
            }
            ui.text_input(&mut self.input).w(240).h(32);
        });
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let case = Case::from_args()?;
    let at = std::env::var("PIXELUI_FOOTPRINT_AT")?;
    let (x, y) = at.split_once(',').ok_or("expected x,y")?;
    let at = (x.parse()?, y.parse()?);
    let options = Options {
        position: Some(at),
        ..Options::new("CPUI footprint")
            .size(WIDTH, HEIGHT)
            .resizable(false)
            .appearance(Appearance::Light)
    };
    Ok(cpui::run(
        options,
        Probe {
            case,
            input: if case == Case::Blank {
                String::new()
            } else {
                INPUT.into()
            },
            clicks: 0,
            ticks: None,
            geometry: None,
            at,
        },
    )?)
}
