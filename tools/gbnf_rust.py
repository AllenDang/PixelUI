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
# format_label/set_text_role style labels. TextField modes: normal, search,
# password. Check revision/range for surrounding edits; never replace a live mark.
# bind_search_suggestions links a List; handle SearchSubmitted/ListActivated,
# apply via Edit::ReplaceAll (one undo). Guards don't cover arbitrary callbacks.
# Never log/display passwords; wait for a confirmed clipboard receipt before cut.
#
# Use RowKey across refreshes; replace_list_rows/move_list_row for lists.
# Box TableView, OutlineView, VirtualGrid. OutlineModel keys parent links.
# Table: column ordering -> sort -> selection -> replace_rows; check is_selected
# and display_index. TableColumnResized gives a clamped logical width.
#
# bind_tab_pages/bind_disclosure_content own visibility; raw PageDeck is separate.
# layout_overlay owns a hidden top-level overlay and its children. bind_dialog_button
# emits DialogResolved; ToolbarSpec links overflow aliases; DropdownSpec anchors menus.
# bind_tooltip uses a hidden noninteractive node; ScrollArea lays out content under
# its clip, with only the viewport node in outer layout.
#
# mount_picker and mount_select own their children; lay out only picker.layout().
# PickerChanged carries typed changes. Browsing months doesn't select. Save
# ColorChange::Committed, not Preview; Cancel restores RGBA. Dates/times are civil.
# ColorWithHex and ColorStudio (text-widgets) preview #RRGGBB (opaque) or
# #RRGGBBAA; invalid text blocks Apply. Enter saves, Escape cancels. Studio
# adds HSV without changing alpha. On CanvasPicked, read Widget::PixelCanvas
# with widget(scene,node), then sample_color(texel) and preview_picker_color.
# The result is a preview, not a saved value or queued event.
# SelectSpec: unique RowKeys, label search, no free text. Down enters results;
# Single commits on activation; Multiple preserves draft across filters until Apply.
# Dismissal cancels. On SelectChanged { node }, read select_keys(scene, node).
#
# Match file results by DialogId. Cancellation is normal; a returned path does
# no I/O. Check capabilities. AX export isn't proof of native reader support.
# appkit-client adapts owner-side UTF-16, not Cocoa callbacks or redaction.
# Async: clone UiSender from Ready/Widget; try_send wakes that window. Update
# its model on Message; Full/Closed return payload. No runtime or services required.
"""