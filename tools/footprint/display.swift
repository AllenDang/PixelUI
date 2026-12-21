// Print a centered global logical position on a screen that can show the entire probe at 2×.
import AppKit

let screens = NSScreen.screens
if let primary = screens.first,
   let screen = screens.first(where: {
       $0.backingScaleFactor == 2 && $0.visibleFrame.width >= 800 && $0.visibleFrame.height >= 640
   }) {
    let area = screen.visibleFrame
    print("\(Int(area.midX - 400)),\(Int(primary.frame.maxY - area.midY - 312))")
} else {
    fatalError("no 2× screen with room for the 800×600 window")
}
