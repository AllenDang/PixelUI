"""Structural Rust drafting route shared by all public API families."""

import re
from collections import defaultdict


def import_rules(rule, q, reference):
    """Constrain the initial PixelUI import to exported paths, with Rust groups."""
    modules = {"pixelui"}
    declarations = defaultdict(set)
    owner = None
    for line in reference.splitlines():
        if line.startswith("# @ "):
            owner = line[4:].split("|", 1)[0]
        elif owner and line.startswith("# mod "):
            modules.add(owner + "::" + line.split()[2])
        elif owner and (item := re.match(
            r"# (?:(?:const|async|unsafe) )*(?:struct|enum|trait|fn|type|const|re-export) (\w+)", line,
        )):
            declarations[owner].add(item[1])

    def rulename(owner):
        return owner.replace("::", "-").replace("_", "-")

    for module in sorted(modules):
        names = set(declarations[module])
        submodules = []
        for child in sorted(modules):
            parent, _, leaf = child.rpartition("::")
            if parent == module:
                names.add(leaf)
                submodules.append([q(leaf + "::"), rulename(child)])
        if module != "pixelui":
            names.add("self")
        name = rulename(module)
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
# COMPOSE for other tasks: start with a `use pixelui::...;` import, then write
# ordinary Rust helpers and fn main(). The first import draws from the public
# export list. The grammar balances delimiters; Cargo checks names in bodies,
# types and ownership. Use the union of Cargo features needed by the chosen APIs.
# No features for scene/input/layout/raster; widgets adds controls on the scene;
# text-edit adds the standalone editor; text-widgets adds mounted text fields.
# desktop-services includes widgets + text-edit, not text-widgets. Add both to
# run editable controls with native services; add accessibility for the bridge.
# The API headings give the public owner path. Read bare type names by searching
# for their declarations. Parentheses/braces show tuple/field construction; use
# the constructor or Default for private fields, and handle Result or Option.
#
# Windows: WindowOptions -> SceneWindow { options, scene, layout, background };
# a WidgetWindow adds its Widgets. Validate before running. run_widget_windows
# only delivers Control events. run_interactive_windows delivers WidgetMessage.
# run_desktop_windows adds DesktopEvent and DesktopAccess; callbacks operate on
# the scene passed to that callback, not the globally focused window.
#
# Scene/layout: insert NodeSpec with a real parent; never forge NodeId. Bind
# widgets after insertion. Keep decorative nodes out of hit testing and focus.
# LayoutNode::Leaf assigns preferred logical size, Row/Column stack them,
# Grid uses columns, Flow wraps, Strip stretches one child, Layer shares bounds,
# and Split uses a SplitPosition and a grip. Measure once; do not independently
# assign the same bounds to multiple layout owners. Splitter::for_layout pairs
# with a measured split. MeasuredLayout::arrange emits physical leaf placements.
# Scene focus/capture are retained logical state; InputState routes normalized
# events. Don't synthesize OS input for app actions; call Widgets::perform.
# Read live built-ins with widget(scene,node). Setters update retained state
# without replaying user messages; handle perform's immediate return yourself.
# User table resize reports a clamped logical width in TableColumnResized.
# Custom non-text primitive: implement CustomWidget for an owned Send+Sync
# type, insert NodeSpec, then bind_custom(&mut scene,node,value). Use the
# regular measured leaf and runner. CustomPaint clips to scene and damage;
# draw from full bounds at physical scale, not from the changing clip. Refine
# hit_test to pass through holes; captured drags can leave the shape. Handle
# CaptureLost/FocusLost, let unused wheel events bubble via Ignored, and return
# Changed to invalidate. edit_custom::<T,_> updates typed state from the app.
# Emit{code,changed} from input or AX sends WidgetMessage::Custom{node,code}
# to the full runner; read richer state via custom_widget::<T> in the callback.
# For native AX add accessibility; a Slider role uses the same state and
# Increment/Decrement actions. One semantic node only; use TextField for IME.
# For a custom host: normalize Input, call InputState::apply on the Scene, read
# Scene::paint_commands in order, take_damage, then use FramePlan::repaint against
# the actual buffer age. Age 0 means unknown. Confirm only after native submit.
#
# Controls/text: use typed ControlId, ControlKind, ControlSpec and ControlChange.
# bind_managed checks interactive flags. A ControlHandle is registry-local;
# ControlId alone is not a cross-window handle. Image and Skin wrap checked pixel
# data; format_label/set_text_role control presentation. label_field names a text
# field. TextField::new uses TextOptions; search/password are explicit modes.
# Use Edit for document changes, check revision/range before surrounding edits,
# and respect an active mark. Clipboard operations go through TextClipboard;
# password owner reads are not redacted, so never route them to labels or logs.
# Search suggestions: create a List, bind_search_suggestions, handle
# SearchSubmitted/ListActivated, and use Edit::ReplaceAll for one undo step.
# Keep UI-only preview separate from the committed text. Guards protect widget
# commands, not arbitrary user callbacks; check is_composing before saving.
#
# Keyed collections: List::from_rows takes ListRow keyed by RowKey. Use
# replace_list_rows for refresh and move_list_row for reorder; get a key with
# list_row_key before keeping a RowIndex across updates. TableModel takes columns
# keyed by ColumnKey and rows keyed by RowKey; TableView wraps it. Set explicit
# TableOrdering when lexical sort is wrong; replace_table_rows preserves surviving
# identities. OutlineModel links parent RowKeys; OutlineView wraps it and reports
# OutlineChanged. VirtualGrid takes tile size, gap and GridItems, fits columns to
# its viewport; refresh with replace_grid_items. Updates don't replay user events.
# Table: TableView::new(TableModel::new(columns, rows)?, 22)? goes inside
# Widget::Table(Box::new(view)). Wrap OutlineView and VirtualGrid likewise;
# List and PixelCanvas take values directly. Read the typed message's node and
# key, then update all views via the callback's &mut Scene and Widgets.
#
# Navigation/overlays: bind_tab_pages and bind_disclosure_content couple controls
# to content; raw PageDeck handles independent navigation. A ScrollArea owns its
# clip and measured content; outside layout owns the viewport. Use a tracked
# Splitter for measured layout. Widget::Overlay + layout_overlay place popup,
# menu, sheet or alert; use typed bind_* relations and handle DialogResolved.
# ToolbarSpec pairs visible buttons with overflow aliases. DropdownSpec binds
# options to an anchor; restore the committed value/cancel separately. Tooltip
# content is a hidden, non-focusable and non-hit-testable node; bind_tooltip owns its bounds.
# Insert overlay root top-level and hidden, parent its measured children to it,
# bind/layout the root separately from window layout, then open it from its
# opener; attach Cancel/Accept via bind_dialog_button, not raw pointer tests.
# For scrolling, use three distinct roles: viewport widget node, its clipping
# descendant, and measured content below the clip. Keep content out of the outer
# layout; with_width_reflow and with_stretched_height are explicit choices.
#
# Drawing/values: PixelCanvas owns view zoom/pan; CanvasPicked gives a source
# Texel, not a physical window position. Image::new needs one premultiplied Pixel
# per texel, made from straight Rgba. For a calendar, CivilMonth::cells returns
# 42 optional dates in a chosen Weekday order: use seven layout columns, inert
# blanks, selectable dates and separate month navigation. CivilTime::add_minutes
# returns the day carry and new clock value. Time zones are app concerns.
# For color, feed Pick or SetChannel into ColorDraft::apply, update a Swatch
# from ColorChange, and save only on Commit. Cancel restores the original.
# Combine Slider/Stepper with Progress/Status through typed ControlChange::Value.
# Visible Spinner schedules work itself. For custom drawing use checked Canvas
# and Pixmap strides in pixels; nine-slice preserves borders; write_xrgb composites
# over the opaque Rgb background into the native word buffer.
#
# Desktop/AX: handle matching DialogId and FileChoice::NoSelection. Path selection
# or FileEvent::Dropped does not read or write; the app decides explicitly.
# Use capabilities before attempting a service and handle failures anyway.
# File picker results are asynchronous and window-local. Treat text writes as
# queued until publish_text returns a confirmed receipt; do not delete on pending.
# accessibility adds the bridge; names, relations and actions are retained, not
# proof of native reader support. appkit-client is a pure UTF-16 owner-side
# adapter; it does not install Cocoa callbacks and snapshots are not redacted.
# Diagnostic entries above are not the ordinary application path.
# Headless tasks don't need a window or unrelated imports. TableModel order:
# new -> set_column_ordering(key, TableOrdering::Natural) -> set_sort(Some(sort))
# -> set_selected(row, true) -> replace_rows; verify is_selected and display_index.
# Surface order: plan -> repaint/fill/write_xrgb -> confirm only on success.
# For an abandoned plan, drop it before calling plan again.
"""