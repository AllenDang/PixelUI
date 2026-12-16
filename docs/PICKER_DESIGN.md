# Desktop picker design

This is the detailed design for two families within the broader [Picker inventory and delivery plan](PICKER_ROADMAP.md).

References: [Ant Design DatePicker](https://ant.design/components/date-picker/) for calendar + time and confirmation, [MUI X DateTimePicker](https://mui.com/x/react-date-pickers/date-time-picker/) for a desktop calendar with digital time columns, [Ant Design ColorPicker](https://ant.design/components/color-picker/) for the swatch trigger and format selection, and [React Spectrum ColorPicker](https://react-spectrum.adobe.com/v3/ColorPicker.html) for the color area, hue/alpha tracks, and precise input.

## Date and time

- One Date & time field shows the saved civil date and 24-hour time. One anchored popup contains the month header, weekday/date grid, scrollable hour and minute columns, and a fixed Apply/Cancel footer. No separate time popup is needed to finish editing a date-time value.
- Month navigation doesn't write the date. The current draft date/hour/minute remain marked; clicking a cell or time list value modifies the draft. Apply commits the pair in one `PickerChanged`, and Escape, Cancel, or an outside click discard it. Selecting an unchanged draft closes without replaying a change.
- Date-only selection closes on activation. A standalone time editor remains available. Date/time are civil values, not timestamps; seconds, time zones, ranges, and relative shortcuts are out of scope.
- Enter/Down opens; arrow keys move within the grid; Enter/Space selects. The time columns use standard list keyboard and accessibility actions, and closing restores focus to the trigger.

## Color

- The trigger shows a checkerboard-backed swatch and the color value. The popup starts with the saturation/value area, followed by hue and opacity gradient tracks. A compact input row switches between Hex and byte RGBA. A small palette of named swatches is optional. No duplicate HSV/RGB sliders, or side-by-side draft/saved debug panels.
- All editors update one RGBA draft. Hue and plane edits preserve alpha; the alpha track preserves RGB. Invalid or incomplete exact text leaves the last valid preview intact and blocks Apply; IME preedit is neither input to the parser nor a commit. Apply saves; Cancel, Escape, or an outside click discard the draft. Canvas sampling uses the source texel, not the checkerboard, and only previews.
- The plane is draggable and keyboard-adjustable. The hue and alpha tracks expose the existing slider accessibility actions; exact input gives an alternative to using the plane. Named preset swatches are ordinary accessible buttons. The footer remains reachable while the body scrolls.

## Verification

Gallery must exercise both integrated popups at its normal and compact sizes. Test focus, draft/commit/cancel, disabled Apply, retained alpha, pixel rendering and the accessibility tree. Keep the existing inline APIs for custom compositions, and document the popup API in the version-matched GBNF. No platform-dependent picker surfaces or additional dependencies.
