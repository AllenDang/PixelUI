use pixelui::{
    desktop::{DesktopAccess, DesktopError, DesktopEvent, DialogId, ScreenColorChoice},
    scene::Rgba,
};

const PICK: DialogId = DialogId(4);

fn sample(desktop: &mut DesktopAccess<'_>) -> Result<bool, DesktopError> {
    if !desktop.screen_color_available() {
        return Ok(false);
    }
    desktop.request_screen_color(PICK)?;
    Ok(true)
}

fn selected(event: DesktopEvent) -> Option<Rgba> {
    if let DesktopEvent::ScreenColorComplete {
        id: PICK,
        choice: ScreenColorChoice::Picked(color),
    } = event
    {
        Some(color)
    } else {
        None
    }
}

fn main() {
    let _request = sample;
    assert_eq!(
        selected(DesktopEvent::ScreenColorComplete {
            id: PICK,
            choice: ScreenColorChoice::NoSelection
        }),
        None
    );
    let color = Rgba {
        red: 12,
        green: 89,
        blue: 250,
        alpha: 255,
    };
    assert_eq!(
        selected(DesktopEvent::ScreenColorComplete {
            id: PICK,
            choice: ScreenColorChoice::Picked(color)
        }),
        Some(color)
    );
}

#[test]
fn no_color_on_cancellation() {
    main();
}
