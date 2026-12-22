# C01 desktop component manifest and implementation order

Internal release inventory, not the AI consumer documentation. The final consumer contract is `docs/api/pixelui.gbnf`. `PRESENT` means a retained public building block exists; it does not claim that its native release matrix has passed. `PARTIAL` identifies a related implementation that cannot yet cover the listed behavior. A `MISSING` row is not offered as working API in any GBNF. Every row below is required in the C01 Gallery unless explicitly stated as a separate platform gate.

Reference: macOS-usable families in Apple's [SwiftUI overview](https://developer.apple.com/documentation/swiftui), [controls and indicators](https://developer.apple.com/documentation/swiftui/controls-and-indicators), [text input and output](https://developer.apple.com/documentation/swiftui/text-input-and-output), [navigation](https://developer.apple.com/documentation/swiftui/navigation), [tables](https://developer.apple.com/documentation/swiftui/tables), [menu and commands](https://developer.apple.com/documentation/swiftui/menus-and-commands), [toolbars](https://developer.apple.com/documentation/swiftui/toolbars) and [modal presentations](https://developer.apple.com/documentation/swiftui/modal-presentations). These are coverage references, not AppKit or SwiftUI widgets embedded in PixelUI. No Apple-only services, web views, video, map views, system menu bar, mobile-only variants or GPU dependency. System IME, window chrome and OS file panels stay native; in-app controls use original pixel chrome.

| ID | Desktop family | Current public evidence | Status | Owner / Gallery acceptance |
|---|---|---|---|---|
| C01-01 | Text, image, combined label, separator | `Widget::Label`, `Image`, `format_label` for an aspect-fit icon, aligned pixel/system text, wrapping and ellipsis, and `Separator` | PRESENT | #57: compare clipped/full paint at three scales and keep the full label in the accessibility tree. |
| C01-02 | Buttons, command/link buttons | `Button(ButtonStyle)` for primary/secondary/destructive treatments, optional `Skin`, and `LinkRequested` | PRESENT | #54/#56: verify disabled and pressed semantics and share typed actions with menus; link never launches a URL automatically. |
| C01-03 | On/off toggle, checkbox and radio choice | `Toggle`, `Check`, `Radio`, `RadioGroup` with arrow navigation | PRESENT | #54/#57: exercise exclusive and disabled choices with pointer, keyboard and accessibility. |
| C01-04 | Sliders, numeric steppers | `Slider` and `Stepper` share `SteppedValue` and typed increments | PRESENT | #54/#57: scalar slider and typed increment/decrement, clipping vs. hit zones, boundaries, keyboard and semantic changes. |
| C01-05 | Progress, spinner, status/gauge, empty state | `Progress`, `Spinner`, and `Status`; only visible spinners schedule an 8 Hz repaint | PRESENT | #54/#57: demonstrate a bounded value, loading, static status and empty/error presentation; no perpetual redraw for static states. |
| C01-06 | Option pickers | `Segment`/`Radio`, anchored `bind_dropdown`, and `mount_select` for searchable single/multiple choice (`text-widgets`) | PRESENT | Exercise keyed selection, filtering, pointer/keyboard/AX actions, and Apply/Escape. |
| C01-07 | Date and time picker | `mount_picker` with `PickerSpec::Date` or `PickerSpec::Time`; typed civil values and `PickerChanged` | PRESENT | Browse across years without changing selection; validate hour/minute bounds, keyboard and AX actions. |
| C01-08 | Color picker and swatches | `PickerSpec::Color`; `ColorWithHex` and `ColorStudio` add Hex or Hex + HSV with `text-widgets`. Canvas picks can preview source colors. | PRESENT | Test alpha, keyboard reachability, validation, and separate preview/commit/cancel. |
| C01-09 | Single-line and multi-line text editing | `TextField` + `TextMode`, `TextEditor`, basic IME | PRESENT | #54/#50: same editor for both modes, grapheme-safe operations, default system fallback and actual CJK input; platform-only acceptance remains independent. |
| C01-10 | Secure text field | `TextField::password`, grapheme masks, no clipboard export, secure AX role, native IME password hint on Wayland only | PRESENT | #54/#57: no clear text in shaping, clipboard export, accessibility, surrounding text or logs; native validation on remaining platforms is separate. |
| C01-11 | Search | `TextField::search`, `SearchSubmitted`, `bind_search_suggestions`, and atomic `Edit::ReplaceAll` | PRESENT | #57: Down enters suggestions, Escape returns to the query without applying, and a chosen row replaces the query in one undo step. The app owns suggestions and results. |
| C01-12 | Forms, labeled content and groups | `Widget::Group` with `GroupKind`, retained form labels/values and disclosure in `desktop_navigation` | PRESENT | #57: exercise labeled values, validation state and focus order. |
| C01-13 | Stacks/grids, content flow and adaptive wrapping | `Row`, `Column`, `Grid`, `Strip`, `Flow`, `Layer`, `Split` | PRESENT | #57: demonstrate wrap/reflow under width and DPI changes. |
| C01-14 | Scroll area, scrollbars and virtual collections | `ScrollArea`, `ScrollPort`, `VirtualGrid`: nested clipping, dual-axis tracks, drag/wheel/keyboard, visible-cell painting/AX | PRESENT | #57: expose both track axes and scroll a large collection; row and tile selection reveal the item. |
| C01-15 | Ordered list, sections and item actions | `List::from_rows`, `ListRowKind`, `ListSelectionMode`, `move_list_row`, `ListActivated` | PRESENT | #57: move a selected row by key; section headings stay inert and item actions remain window-local. |
| C01-16 | Table | `TableModel`, `TableView`: stable keyed selection, sortable headers, adjustable widths, visible row/cell AX | PRESENT | #57: sort and resize without moving selection to a different key. |
| C01-17 | Disclosure group and outline tree | Group and toggle composition, `OutlineModel`, `OutlineView`: persistent keyed expansion, virtual rows and keyboard navigation | PRESENT | #57: verify collapse redirects selected descendants and drops hidden AX rows. |
| C01-18 | Tabs and navigation stack | `ControlKind::Tab` and `PageDeck` with `PageMode::{Tabs,Stack}` | PRESENT | #57: switch, push and pop with deterministic focus restoration. |
| C01-19 | Split panes, sidebar, inspector | `LayoutNode::Split` and `Splitter`: pointer/keyboard/AX divider with minimum sizes | PRESENT | #57: resize and toggle an inspector, preserving visible pane ownership. |
| C01-20 | In-app command menus and context menus | `bind_menu_button`, `bind_context_menu`, side submenus, `CommandItem` and local `Shortcut` | PRESENT | #57: exercise submenu/back, disabled and checked entries, keyboard/context invocation and shared command state; active native composition takes precedence. |
| C01-21 | Toolbars and action groups | `GroupKind::Toolbar`, `ToolbarSpec` and retained More menu share command identities and state | PRESENT | #57: narrow the toolbar to move a suffix to More; activating a command still routes to the same ID. |
| C01-22 | Tooltip and anchored popover | `bind_tooltip`, `layout_overlay(..., Anchor(...))`, `Popup` | PRESENT | #57: hover and F1 show a non-capturing tooltip; popovers flip and clamp to the viewport and dismiss on Escape/outside press. |
| C01-23 | Dialog, alert/confirm, modal sheet | `Dialog`, `Alert`, `Sheet`; `bind_dialog_button` and typed `DialogResolved` | PRESENT | #57: verify Cancel-first focus, explicit accept, Escape, modal AX scope and parent focus restoration. |
| C01-24 | Pixel canvas/image preview | `PixelCanvas`, explicit physical zoom and texel hit | PRESENT | #57: selected texel, captured drag, centered/integer zoom, then confirm repaint and hit equivalence under clip and scale. |
| C01-25 | Desktop accessibility and clipboard/file-service demo | AccessKit projection, `run_desktop_windows` | PARTIAL | #45/#57: same cross-process Unicode clipboard, native open/save/cancel and drop, observable accessibility names/states/actions. The Gallery demonstrates real services; T4 must still pass on native targets. |

## CPUI comparison

Compared with the local CPUI catalog and `crates/cpui/src/ui` sources. Coverage
here means there is a retained PixelUI control or composition, not a port of
CPUI's immediate-mode API or a promise of identical options.

| CPUI family | PixelUI counterpart |
|---|---|
| Text, images, icons, controls, pickers, tabs, lists, tables, trees, scrolling, canvas | Existing retained controls; use `GroupKind::Form`, `label_field`, and ordinary labels for fields/forms. Use tab/segment controls in a column with a split pane for sidebars, and segments or toggles for single/multi button groups. |
| Empty state, dialog, sheet/drawer, popover, hover help | Existing `StatusKind::Empty`, overlay layout, modal `Sheet`/`Dialog`, `Popup`, and tooltip binding. The slide animation and touch-specific presentation are not PixelUI contracts. |
| Avatar/group, badge, key cap, skeleton, inline alert, description list | `widgets::components::display`; layout the returned nodes with ordinary leaves. Skeletons are static placeholders. |
| Breadcrumb, pagination, steps | `widgets::components::navigation`; compose their layout with `with_layout` before measuring. Handle typed navigation requests in the app. |
| Collapsible, accordion | `widgets::components::disclosure`; body state survives hiding. The app owns geometry (no collapse animation or automatic layout compaction). |
| Rich text | `widgets::components::rich_text`; shaped, wrapping, styled display runs. No markup parsing, selection, or clickable spans. |
| Calendar range / date-range picker | Inline `PickerSpec::CalendarRange` plus the existing transactional `PickerSpec::DateRange` popup. |
| Reorderable list | `List::from_rows(...).with_reordering()`; drag or Alt/Option+Up/Down emits `ListReordered` with stable keys. This reorders list rows, not arbitrary subtrees or cross-window drag payloads. |
| In-window menu bar | `bind_menu_bar` groups existing anchored menu buttons; not a native desktop menu bar. |
| Floating panel | `widgets::components::floating`; drag or use arrow keys on its title and optional lower-right resize grip. |
| Toast | `widgets::components::toast`; nonmodal and window-local, with timed or persistent notifications. |

In the Gallery, open **Interface → Patterns** for breadcrumbs, pagination and steps, display widgets, disclosure and accordion, rich text, inline range selection, a floating inspector, and toasts. **Interface → Menus** has the in-window menu bar, and **Interface → Tabs & Pages** has the reorderable list (open the details page). The same composites panel also runs on its own with `cargo run --locked --features widgets --example components`.

## Shared constraints

- New variants use the existing retained ownership, `Scene` clipping/invalidation, focus/capture, public typed actions and local window routing. Compose labels, shells, buttons and overlays rather than inventing an independent event, focus, text or layout stack per family.
- Apply the same core checks in headless and native paths: compare clipped/full renders at 1×/1.25×/2×, pointer and keyboard, focus cleanup after hide/remove/modal handling, disabled/selected semantics, bounds and invalid inputs. Keep input and paint mapping consistent. Include stable roles/names/actions wherever a native adapter exposes them. Interactive families require an observable state or action in the Gallery, not a static picture.
- Keep healthy low-end execution by using one CPU renderer, no compulsory bundled fonts, no mandatory GPU or hosted service, bounded caches, and lazy/virtual collections where needed. Measure representative pan and text cases again after behavior or backend changes.
- For the final single GBNF, canonical means one typed creation/operation path per behavior. Write matching grammar fixtures when APIs change. Generic composition is allowed; separate required docs or invented no-op demonstration APIs are not.

See [bound widget properties and events](WIDGET_RUNTIME_API.md) for runtime reads and writes, semantic events, and construction-only settings.

## External primitives

An application crate can bind its own non-text CPU primitive without adding a built-in `Widget` variant. The [single API reference](api/pixelui.gbnf) gives the wiring contract. The [wave scrubber](../tools/fixtures/gbnf/compose_custom.rs) is an independent crate fixture for drawing, hit testing, focus/capture, and single-node accessibility; it is not a new C01 Gallery requirement. Native text editing and virtual AX children remain outside this extension boundary.

## Gallery acceptance

Validate C01 using the complete ordinary [Gallery](BUILD.md#run-the-complete-gallery), not the smaller component demos. Keep built-in ASCII lettering and system fallback for CJK in the default build; report the optional `pixel-font-zh-hans` asset separately. Keep Q01 release inventory, Q02/Q03 performance, and native IME and desktop acceptance independent of C01.
