"""Structural Rust drafting route shared by all public API families."""

import re
from collections import defaultdict

from gbnf_public_api import heading_fields, owner_path


def import_rules(rule, q, reference):
    """Constrain the initial PixelUI import to exported paths, with Rust groups."""
    modules = {"pixelui"}
    declarations = defaultdict(set)
    owner = None
    for line in reference.splitlines():
        if heading := heading_fields(line):
            owner = owner_path(heading[0])
        elif owner and (module := re.match(r"# ?mod (\w+)", line)):
            modules.add(owner + "::" + module[1])
        elif owner and (item := re.match(
            r"# ?(?:(?:const|async|unsafe) )*(?:struct|enum|trait|fn|type|const|re-export) (\w+)", line,
        )):
            declarations[owner].add(item[1])

    # Rule identifiers are internal; import terminals retain exact Rust paths.
    # Number each module once instead of repeating nested names in every rule.
    names_by_module = {module: f"pi-{i}" for i, module in enumerate(sorted(modules))}
    names_by_module["pixelui"] = "pixelui"
    for module in sorted(modules):
        names = set(declarations[module])
        submodules = []
        for child in sorted(modules):
            parent, _, leaf = child.rpartition("::")
            if parent == module:
                names.add(leaf)
                submodules.append([q(leaf + "::"), names_by_module[child]])
        if module != "pixelui":
            names.add("self")
        name = names_by_module[module]
        part = name + "-i"
        tail = name + "-t"
        more = name + "-m"
        yield rule(name, [part], [q("{"), "space", part, "space", tail])
        yield rule(tail, [q("}")], [q(","), "space", more])
        yield rule(more, [q("}")], [part, "space", tail])
        leaf = name + "-e"
        yield rule(part, [leaf, "import-alias?"], [q("*")], *submodules)
        yield rule(leaf, *([q(value)] for value in sorted(names)))


# Delimiters and literals are grammatical. Rust itself checks expression
# syntax, identifier resolution, type relations, feature gates, and borrowing.
# Keep the first PixelUI import and a main function mandatory. Other imports,
# local declarations, helpers and event handlers are ordinary Rust, not a DSL.
def rust_rules(rule, literal, reference):
    q = literal
    return [
        rule("compose-app", [q("use pixelui::"), "pixelui", "space", q(";"), "rust-items", q("pub ") + "?", q("fn main()"), "rust-header", "rust-block", "rust-items"]),
        *import_rules(rule, q, reference),
        rule("import-alias", [q(" as "), "rust-name"]),
        rule("space", [], [r"[ \t\n\r]", "space"]),
        rule("rust-items", ["space"], ["space", "rust-item", "rust-items"]),
        rule("rust-item", [q("use "), "rust-import", "space", q(";")],
             [q("fn "), "rust-header", "rust-block"],
             [q("const "), "rust-statement", q(";")],
             [q("static "), "rust-statement", q(";")],
             [q("type "), "rust-statement", q(";")],
             [q("struct "), "rust-header", "rust-block"],
             [q("struct "), "rust-statement", q(";")],
             [q("enum "), "rust-header", "rust-block"],
             [q("impl "), "rust-header", "rust-block"],
             [q("trait "), "rust-header", "rust-block"],
             [q("mod "), "rust-header", "rust-block"],
             [q("pub "), "rust-item"],
             ["rust-comment"],
             [q("#["), "rust-body", q("]"), "space", "rust-item"]),
        rule("rust-import", ["rust-name"], ["rust-name", q("::"), "rust-import"],
             ["rust-name", q(" as "), "rust-name"], [q("*"), "space"],
             [q("{"), "space", "rust-import-list", q("}")]),
        rule("rust-import-list", ["rust-import", "space"],
             ["rust-import", "space", q(","), "space"],
             ["rust-import", "space", q(","), "space", "rust-import-list"]),
        rule("rust-name", [r"[A-Za-z_]", "rust-name-tail"]),
        rule("rust-name-tail", [], [r"[A-Za-z0-9_]", "rust-name-tail"]),
        rule("rust-header", [], ["rust-head-token", "rust-header"]),
        rule("rust-statement", [], ["rust-head-token", "rust-statement"], ["rust-block", "rust-statement"]),
        rule("rust-body", [], ["rust-head-token", "rust-body"], ["rust-block", "rust-body"], [q(";"), "rust-body"]),
        rule("rust-block", [q("{"), "rust-body", q("}")]),
        rule("rust-head-token", [r"[A-Za-z0-9_ \t\n\r.,:=<>!?&|+*/%@#$^~\-]"],
             [q("("), "rust-body", q(")")], [q("["), "rust-body", q("]")],
             ["rust-string"], ["rust-character"], [q("'"), "rust-name"], ["rust-comment"]),
        rule("rust-comment", [q("//"), "rust-comment-data", q("\n")]),
        rule("rust-comment-data", [], [r"[^\n]", "rust-comment-data"]),
        rule("rust-string", [q('"'), "rust-string-data", q('"')]),
        rule("rust-string-data", [], [r'[^"\\\x00-\x1F\x7F]', "rust-string-data"], ["rust-escape", "rust-string-data"]),
        rule("rust-character", [q("'"), r"[^'\\\x00-\x1F\x7F]", q("'")], [q("'"), "rust-escape", q("'")]),
        rule("rust-escape", [q("\\"), r'''["'\\nrt0]'''], [q("\\x"), r"[0-7]", "hex"], [q("\\u{"), "hex{1,6}", q("}")]),
        rule("hex", [r"[0-9a-fA-F]"]),
    ]


RECIPES = """\
# Compose: start with a public use pixelui::...; import. GBNF balances Rust;
# Cargo checks types and ownership. API headings show owners and feature gates.
# Use constructors/Default for private fields. desktop-services doesn't imply text-widgets.
# WindowOptions -> SceneWindow; WidgetWindow adds Widgets. run_widget_windows
# only sends Control; run_interactive_windows sends WidgetMessage;
# run_desktop_windows adds services via DesktopAccess and DesktopEvent.
#
# Insert NodeSpec and bind_managed. Decorative nodes are not focusable or hittable.
# Leaf supplies preferred logical size; measure the tree once. Strip stretches,
# Flow wraps, Layer shares bounds. Pair SplitPosition and grip with Splitter::for_layout.
# MeasuredLayout::arrange returns physical placements; don't duplicate bounds owners.
# Use widget(scene,node) to read live properties. Handle perform's result directly;
# route normalized input instead of synthesizing OS events.
#
# CustomWidget: own Send+Sync data; insert NodeSpec, bind_custom, measure a leaf.
# Paint from full physical bounds within the supplied clip. hit_test can pass
# through holes; captured drags can leave bounds. Handle CaptureLost/FocusLost;
# Ignored bubbles a wheel; Changed invalidates. edit_custom::<T,_> mutates state.
# Emit{code,changed} sends Custom{node,code}; read with custom_widget::<T>.
# Custom AX has one node. Slider actions share state; use TextField for IME.
# Custom host: apply normalized Input, read paint_commands/take_damage, then
# FramePlan::repaint/write_xrgb with actual buffer age (0 unknown). Confirm only
# after successful native submit; drop abandoned plans. Image::new needs premultiplied Pixels.
#
# format_label/set_text_role style labels. TextField: normal/search/password.
# Check revision/range for surrounding edits; never replace a live mark.
# set_icon uses Icon::named or from_pattern (# ink, . transparent); size the host.
# set_item_icon uses RowKey; set an accessible name on an icon-only button.
# bind_search_suggestions links a List; handle SearchSubmitted/ListActivated,
# apply via Edit::ReplaceAll (one undo). Guards don't cover arbitrary callbacks.
# Never log/display passwords; wait for a confirmed clipboard receipt before cut.
#
# Use RowKey across refreshes; replace_list_rows/move_list_row for lists.
# Use List::from_rows(...).with_reordering() for drag and Alt/Option+Up/Down.
# Save the keys from ListReordered; don't call move_list_row again for that event.
# Box TableView, OutlineView, VirtualGrid. OutlineModel keys parent links.
# Table: column ordering -> sort -> selection -> replace_rows; check is_selected
# and display_index. TableColumnResized gives a clamped logical width.
#
# bind_tab_pages/bind_disclosure_content own visibility; raw PageDeck is separate.
# layout_overlay owns a hidden top-level overlay and its children. bind_dialog_button
# emits DialogResolved; ToolbarSpec links overflow aliases; DropdownSpec anchors menus.
# bind_tooltip uses a hidden noninteractive node; ScrollArea lays out content under
# its clip, with only the viewport node in outer layout.
# Retained composites live under widgets::components. Breadcrumb and Pagination
# map WidgetEvent to app navigation via action(); use with_layout before measuring.
# Steps reflects app state. Collapsible/Accordion bind ordinary disclosure controls
# to caller-laid-out body roots; hidden bodies retain their child state.
# display mounts passive avatar, skeleton, badge, key cap, and banner nodes;
# RichText renders styled runs on one passive node (no markup or interactive spans).
# FloatingPanel owns its shell and body layout; mount its leaves via layout_body,
# not the outer layout. show_toast mounts a nonmodal, window-local notification.
# bind_menu_bar groups sibling headings after layout_overlay and bind_menu_button.
#
# Lay out picker.layout(). Date closes on pick; other popups Apply, Esc cancels.
# mount_civil_picker: YYYY-MM-DD, HH:MM, month jump and inclusive CivilLimits.
# DateRange includes both endpoints; text-widgets adds exact entry.
# CalendarRange is inline: choose both endpoints to emit the inclusive range;
# Escape discards the pending endpoint without altering the committed range.
# Period represents civil month/year/quarter/ISO week, never an invented date.
# Popup Color has an SV plane, hue/opacity, and (text-widgets) Hex or R,G,B,A
# bytes. Hex accepts #RRGGBB (opaque) or #RRGGBBAA; invalid text/preedit blocks
# Apply. Inline Hex/Studio also accept Hex. Save ColorChange::Committed, not Preview.
# On CanvasPicked, read Widget::PixelCanvas via widget(scene,node). Pass
# sample_color(texel) to preview_picker_color; no save or queued event.
# mount_select_list uses unique ListRows (Section headings, Disabled options);
# set searchable:false for fixed choices. Single commits on activation, Multiple
# keeps chips and Clear provisional until Apply. Read select_keys on SelectChanged.
# ComboBox Strict saves choices only; FreeText allows Enter to save typed text.
# ComboQuery: use text_editor and return replace_combo_options with its revision.
# Read combo_value on ComboChanged. IME marks never submit.
# Font picker: installed faces/size (8–72 px); read font_picker_value on FontChanged.
# Asset picker uses app data and preserves keys across refresh. Read asset_picker_keys on AssetChanged.
# TreePickerSpec uses one OutlineItem forest. Tree expands; Cascade browses
# levels. Search keeps ancestor paths. Apply emits TreePickerChanged; read path.
# NumberInputSpec uses scaled i64 (175 at 2 decimals = 1.75). Enter saves;
# Up/Down step, Escape restores. NumberChanged returns the scaled value.
# RangeSliderSpec requires aligned bounds/values; min_gap rounds up to a step.
# RangeSliderChanged emits both endpoints; the handles cannot cross.
# Command palette: use a window-local Shortcut to open; CommandInvoked returns
# an app command ControlId. Row shortcuts are hints, not registrations.
# Symbol picker uses app data. Insert edits the target once, with normal undo.
# Recorder rebinds a command only while focused; Escape leaves it unchanged.
# time-zones: read the IANA name on SelectChanged; resolve_local_time reports
# gap/fold explicitly. Store name, not index, and check the bundled version.
# Gradients: stops use offsets 0–1000; Apply commits. Sample straight sRGB+A.
# screen-color: check screen_color_available before requesting a native sample.
# Only ScreenColorChoice::Picked carries color on ScreenColorComplete.
#
# FileDialog::Options: check file_dialog_options. Folder, batch, and single
# results differ. Initial directory is absolute; filters are bare extensions.
# Match DialogId; NoSelection has no path. Selection does no I/O.
# appkit-client adapts owner-side UTF-16, not Cocoa callbacks or redaction.
# Async: clone UiSender from Ready/Widget; try_send wakes that window. Update
# its model on Message; Full/Closed return payload. No runtime or services required.
"""