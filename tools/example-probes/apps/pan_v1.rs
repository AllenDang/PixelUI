//! Development-only runner. No replay or benchmark switches in the shipped demos.

use pixelui::desktop::pan_v1::{self, Size, Work};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command, path] if command == "fixture" => pan_v1::write_fixture(path.as_ref())?,
        [command, size] => {
            let size = match size.as_str() {
                "1080p" => Size::Hd,
                "4k" => Size::Uhd,
                _ => return Err("size must be 1080p or 4k".into()),
            };
            match command.as_str() {
                "oracle" => pan_v1::verify_offscreen(size)?,
                "verify" => pan_v1::run(size, Work::Verify)?,
                "measure" => pan_v1::run(size, Work::Measure)?,
                "idle" => pan_v1::run(size, Work::Idle)?,
                "passive-idle" => pan_v1::run(size, Work::PassiveIdle)?,
                "passive-measure" => pan_v1::run(size, Work::PassiveMeasure)?,
                _ => return Err("unknown pan-v1 command".into()),
            }
        }
        _ => {
            return Err(
                "usage: pan_v1 (oracle|verify|measure|idle|passive-measure|passive-idle) (1080p|4k) | fixture PATH".into(),
            );
        }
    }
    Ok(())
}
