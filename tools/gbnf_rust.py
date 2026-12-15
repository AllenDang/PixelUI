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
# Use bind_managed for input flags and ControlHandle for registry-local identity.
# format_label/set_text_role style labels; label_field names text fields.
# TextField::new takes TextOptions; search/password have explicit modes.
# For surrounding edits check revision/range; never overwrite an active mark.
# Clipboard uses TextClipboard. Never display/log unredacted password reads.
# Bind a List with bind_search_suggestions, handle SearchSubmitted/ListActivated,
# and apply a choice with Edit::ReplaceAll (one undo). Keep previews separate;
# check is_composing before saving; guards do not protect arbitrary app callbacks.
#
# Use RowKey, not RowIndex, across refreshes. List::from_rows takes ListRow;
# replace_list_rows refreshes and move_list_row reorders. TableModel uses
# ColumnKey/RowKey; set TableOrdering explicitly if lexical ordering is wrong.
# TableView::new(model, 22)? goes in Widget::Table(Box::new(view)). Box OutlineView
# and VirtualGrid likewise. OutlineModel keys parent links; VirtualGrid fits
# tiles to its viewport. Refreshes preserve surviving keys without replaying events.
#
# bind_tab_pages and bind_disclosure_content link controls to content; raw PageDeck
# is independent. Use a tracked Splitter with measured layout. Create a hidden
# top-level Widget::Overlay; layout_overlay owns its bounds and measured children.
# Use bind_dialog_button for typed DialogResolved. ToolbarSpec pairs buttons with
# overflow aliases. DropdownSpec anchors options; cancellation preserves the value.
# bind_tooltip positions a hidden, noninteractive tip. For ScrollArea, measure
# content below a separate clip; outer layout owns only the viewport node.
#
# Pickers: mount_picker(scene, parent, PickerSpec::{Date,Time,Color}) owns the
# children; include only picker.layout() in outer layout. Handle PickerChanged
# with the root node and typed change. Browsing months doesn't select. Save
# ColorChange::Committed, not Preview; Cancel restores the saved RGBA. Dates and
# times are civil values. set_picker_value doesn't replay user events.
# CanvasPicked gives a source Texel. Image::new needs premultiplied Pixels.
# Custom drawing uses clipped Canvas/Pixmap; write_xrgb composites onto opaque Rgb.
#
# Match file results by DialogId. NoSelection and cancel are normal; selecting
# or dropping a path does no I/O. Check capabilities and handle service errors.
# Don't delete text on a pending clipboard transfer; wait for a confirmed receipt.
# accessibility exports retained names/actions, not proof of reader support.
# appkit-client is an owner-side UTF-16 adapter, not Cocoa callbacks or redaction.
# Headless tasks need no runner. Table order: set_column_ordering -> set_sort ->
# set_selected -> replace_rows; check is_selected and display_index.
# Surface: plan -> repaint/write_xrgb -> confirm on success; drop abandoned plans.
"""