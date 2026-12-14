"""Open a real Gallery panel using AT-SPI from a separate process under Xvfb.

Run via dbus-run-session; requires python3-gi, the Atspi typelib and at-spi2-core.
"""

import argparse
import os
import subprocess
import time
from importlib import import_module
from pathlib import Path

import gi
from gallery_wayland_smoke import terminate
from gallery_x11_smoke import run, wait_display, wait_window
from linux_native_pair_smoke import send_wm_delete

gi.require_version("Atspi", "2.0")
Atspi = import_module("gi.repository.Atspi")
GLib = import_module("gi.repository.GLib")


def find_named(node, name, level=0):
    if node is None or level > 12:
        return None
    if node.get_name() == name:
        return node
    for index in range(min(128, node.get_child_count())):
        if child := find_named(node.get_child_at_index(index), name, level + 1):
            return child
    return None


def wait_for(proc, get, message):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline and proc.poll() is None:
        GLib.MainContext.default().iteration(False)
        try:
            if result := get():
                return result
        except GLib.Error:
            pass  # The AT-SPI tree can change while a panel registers.
        time.sleep(0.05)
    raise RuntimeError(f"{message}; process status: {proc.poll()}")


def set_enabled(env):
    subprocess.run(
        [
            "gdbus",
            "call",
            "--session",
            "--dest",
            "org.a11y.Bus",
            "--object-path",
            "/org/a11y/bus",
            "--method",
            "org.freedesktop.DBus.Properties.Set",
            "org.a11y.Status",
            "IsEnabled",
            "<true>",
        ],
        env=env,
        check=True,
        capture_output=True,
        timeout=6,
    )


def find_window(gallery, title):
    root = Atspi.get_desktop(0)
    for i in range(root.get_child_count()):
        application = root.get_child_at_index(i)
        if application.get_process_id() == gallery.pid:
            return find_named(application, title)
    return None


def window_node(gallery, title, name):
    return wait_for(
        gallery,
        lambda: find_named(find_window(gallery, title), name),
        f"No external AT-SPI node {name!r} in {title!r}",
    )


def exercise(
    binary,
    env,
    check_calendar=False,
    check_numeric=False,
    check_selection=False,
    check_component=False,
    check_relations=False,
    check_text=False,
    check_line_edges=False,
    calendar_reopens=1,
    check_table=False,
    check_outline=False,
    trace_alloc=None,
    check_x11_wheel=False,
    wheel_retires_path=False,
    check_x11_move=False,
    check_table_keyboard=False,
):
    app_env = env if trace_alloc is None else dict(env, LD_PRELOAD=str(trace_alloc))
    with subprocess.Popen([binary], env=app_env) as gallery:
        try:
            original = wait_window(gallery, "PixelUI — Gallery", env)

            press(window_node(gallery, "PixelUI — Gallery", "Controls & status"))
            panel = wait_window(gallery, "PixelUI — Indicators", env)
            if panel == original:
                raise RuntimeError("AT-SPI action failed to open a distinct panel")
            print("External AT-SPI action opened the Indicators window", flush=True)
            windows = [original, panel]
            if check_numeric:
                numeric_control(gallery)
            if check_component:
                component_control(gallery, screen=True)
            if check_x11_move:
                component_after_move(gallery, env, panel)
            if check_calendar:
                windows.append(exercise_calendar(gallery, env, calendar_reopens))
            if check_selection:
                press(window_node(gallery, "PixelUI — Gallery", "Tabs & forms"))
                windows.append(wait_window(gallery, "PixelUI — Navigation", env))
                selection_control(gallery)
            if check_table or check_x11_wheel or check_table_keyboard:
                press(window_node(gallery, "PixelUI — Gallery", "Tables"))
                table_window = wait_window(gallery, "PixelUI — Table", env)
                windows.append(table_window)
                if check_x11_wheel:
                    table_wheel_control(
                        gallery, env, table_window, retires_path=wheel_retires_path
                    )
                if check_table:
                    table_control(gallery)
                if check_table_keyboard:
                    table_keyboard_control(gallery, env, table_window)
            if check_outline:
                press(window_node(gallery, "PixelUI — Gallery", "Outline & inspector"))
                outline = wait_window(gallery, "PixelUI — Outline", env)
                windows.append(outline)
                run(env, "windowfocus", "--sync", outline)
                outline_control(gallery, lambda key: run(env, "key", key))
            if check_relations or check_text or check_line_edges:
                press(window_node(gallery, "PixelUI — Gallery", "Search & password"))
                forms = wait_window(gallery, "PixelUI — Text forms", env)
                windows.append(forms)
                if check_text:
                    text_control(gallery)
                if check_line_edges:
                    text_line_edges(gallery, env, forms)
                if check_relations:
                    relations_control(gallery)
            for window in reversed(windows):
                send_wm_delete(window, env["DISPLAY"])
            if gallery.wait(timeout=5) != 0:
                raise RuntimeError("Gallery did not exit cleanly after native closure")
        finally:
            terminate(gallery)


def press(node):
    if Atspi.Action.get_n_actions(node) < 1 or not Atspi.Action.do_action(node, 0):
        raise RuntimeError(f"AT-SPI action rejected for {node.get_name()!r}")


def relations_control(gallery):
    title = "PixelUI — Text forms"
    search = window_node(gallery, title, "Search")

    def targets():
        return [
            relation.get_target(index)
            for relation in search.get_relation_set()
            if relation.get_relation_type() == Atspi.RelationType.CONTROLLER_FOR
            for index in range(relation.get_n_targets())
        ]

    live = wait_for(gallery, targets, "Missing search-to-suggestions relation")
    if len(live) != 1 or live[0].get_role() != Atspi.Role.LIST_BOX:
        raise RuntimeError("AT-SPI search controls the wrong accessible")
    press(window_node(gallery, title, "Clear query"))
    wait_for(
        gallery, lambda: not targets(), "Hidden suggestions are still in the relation"
    )
    print(
        "External AT-SPI resolved the search relation and dropped its hidden target",
        flush=True,
    )


def text_control(gallery):
    title = "PixelUI — Text forms"
    search = window_node(gallery, title, "Search")
    password = window_node(gallery, title, "Password")
    text_interfaces = {"Text", "EditableText"}

    def interfaces(node):
        return {name.rsplit(".", 1)[-1] for name in node.get_interfaces()}

    if text_interfaces & interfaces(password):
        raise RuntimeError("AT-SPI exposed the password's editable document")
    if not text_interfaces <= interfaces(search):
        raise RuntimeError("AT-SPI did not expose the real search editor")
    api = Atspi.Text

    def read():
        return api.get_text(search, 0, -1)

    if read() != "中文" or api.get_character_count(search) != 2:
        raise RuntimeError("AT-SPI initial Unicode document is wrong")

    events = []
    expected = []

    def changed(event, *_):
        if event.source == search:
            events.append((event.type, event.detail1, event.detail2, event.any_data))

    event_name = "object:text-changed"
    listener = Atspi.EventListener.new(changed)
    if not listener.register(event_name):
        raise RuntimeError("Failed to subscribe to external AT-SPI text events")
    try:
        previous = "中文"
        for value in ("Aé東京👩‍💻", "", "中文"):
            if previous:
                expected.append((f"{event_name}:delete", 0, len(previous), previous))
            if value:
                expected.append((f"{event_name}:insert", 0, len(value), value))
            if not Atspi.EditableText.set_text_contents(search, value):
                raise RuntimeError("AT-SPI rejected whole-document replacement")

            def changed_and_signaled(value=value):
                context = GLib.MainContext.default()
                while context.pending():
                    context.iteration(False)
                return read() == value and events == expected

            wait_for(
                gallery,
                changed_and_signaled,
                "AT-SPI did not edit and signal the retained search",
            )
            if api.get_character_count(search) != len(value) or api.get_caret_offset(
                search
            ) != len(value):
                raise RuntimeError("AT-SPI offsets are not Unicode scalar indices")
            if value.startswith("A") and api.get_text(search, 1, 4) != "é東京":
                raise RuntimeError("AT-SPI Unicode subrange used the wrong units")
            if value.startswith("A") and api.get_text(search, 5, 6) != "\u200d":
                raise RuntimeError(
                    "AT-SPI read rounded a scalar offset inside a grapheme"
                )
            previous = value
    finally:
        listener.deregister(event_name)
    print(
        "External AT-SPI read, edited and signaled Unicode text with password isolation",
        flush=True,
    )


def text_line_edges(gallery, env, window):
    search = window_node(gallery, "PixelUI — Text forms", "Search")
    run(env, "windowfocus", "--sync", window)
    if not Atspi.Component.grab_focus(search):
        raise RuntimeError("AT-SPI could not focus the X11 search field")
    value = Atspi.Text.get_text(search, 0, -1)
    if not value:
        raise RuntimeError("Expected a nonempty X11 search fixture")
    run(env, "key", "End")
    wait_for(
        gallery,
        lambda: Atspi.Text.get_caret_offset(search) == len(value),
        "Could not seed the X11 caret at the end of the search field",
    )

    caret_event = "object:text-caret-moved"
    selection_event = "object:text-selection-changed"
    events = []

    def changed(event, *_):
        if event.source == search:
            events.append((event.type, event.detail1))

    def poll():
        context = GLib.MainContext.default()
        while context.pending():
            context.iteration(False)

    listener = Atspi.EventListener.new(changed)
    registered = []
    try:
        for name in (caret_event, selection_event):
            if not listener.register(name):
                raise RuntimeError(f"Failed to subscribe to AT-SPI {name}")
            registered.append(name)
        run(env, "key", "Home")

        def at_start():
            poll()
            return (
                Atspi.Text.get_caret_offset(search) == 0 and (caret_event, 0) in events
            )

        wait_for(gallery, at_start, "X11 Home did not publish the new caret")
        events.clear()
        run(env, "key", "shift+End")

        def selected():
            poll()
            if (
                Atspi.Text.get_caret_offset(search) == len(value)
                and Atspi.Text.get_n_selections(search) == 1
                and (caret_event, len(value)) in events
                and any(name == selection_event for name, _ in events)
            ):
                span = Atspi.Text.get_selection(search, 0)
                return (span.start_offset, span.end_offset) == (0, len(value))
            return False

        wait_for(gallery, selected, "X11 Shift+End did not publish the new selection")
    finally:
        for name in registered:
            listener.deregister(name)
    if Atspi.Text.get_text(search, 0, -1) != value:
        raise RuntimeError("X11 line navigation changed the search document")
    print("X11 Home and Shift+End published caret and selection events", flush=True)


def component_control(gallery, *, screen):
    title = "PixelUI — Indicators"
    window = wait_for(gallery, lambda: find_window(gallery, title), "Missing AX window")
    node = window_node(gallery, title, "Completion")
    api = Atspi.Component
    for coord in (Atspi.CoordType.WINDOW, Atspi.CoordType.SCREEN):
        rect = api.get_extents(node, coord)
        if coord == Atspi.CoordType.SCREEN and not screen:
            if (rect.x, rect.y, rect.width, rect.height) != (-1, -1, -1, -1):
                raise RuntimeError("Wayland AX invented a screen origin")
            if api.get_accessible_at_point(window, 0, 0, coord) is not None:
                raise RuntimeError("Wayland AX accepted an undefined screen hit")
            continue
        if rect.width <= 0 or rect.height <= 0:
            raise RuntimeError("AT-SPI did not expose valid indicator extents")
        x, y = rect.x + rect.width // 2, rect.y + rect.height // 2
        if not api.contains(node, x, y, coord) or api.contains(
            node, x, rect.y - 2, coord
        ):
            raise RuntimeError("AT-SPI Contains disagrees with the indicator bounds")
        hit = api.get_accessible_at_point(window, x, y, coord)
        if (
            hit is None
            or hit.get_name() != "Completion"
            or hit.get_role() != node.get_role()
        ):
            raise RuntimeError("AT-SPI hit did not resolve to the retained indicator")
    if api.get_layer(node) != Atspi.ComponentLayer.WIDGET:
        raise RuntimeError("AT-SPI indicator did not expose the widget layer")
    print(
        "External AT-SPI Component resolved retained geometry and hit testing",
        flush=True,
    )


def component_after_move(gallery, env, native_window):
    window = window_node(gallery, "PixelUI — Indicators", "PixelUI — Indicators")
    node = window_node(gallery, "PixelUI — Indicators", "Completion")
    api = Atspi.Component

    def bounds(coord):
        rect = api.get_extents(node, coord)
        return (rect.x, rect.y, rect.width, rect.height)

    x, y, width, height = bounds(Atspi.CoordType.WINDOW)
    if width <= 0 or height <= 0:
        raise RuntimeError("Indicator has no window-relative geometry before move")
    original = bounds(Atspi.CoordType.SCREEN)
    # The disposable Xvfb server has no WM; these are the client coordinates.
    left, top = (350, 210) if original[:2] != (x + 350, y + 210) else (200, 140)
    run(env, "windowmove", native_window, str(left), str(top))

    def moved():
        if bounds(Atspi.CoordType.WINDOW) != (x, y, width, height):
            return False
        if bounds(Atspi.CoordType.SCREEN) != (x + left, y + top, width, height):
            return False
        hit = api.get_accessible_at_point(
            window, x + left + width // 2, y + top + height // 2, Atspi.CoordType.SCREEN
        )
        return hit is not None and hit.path == node.path

    wait_for(gallery, moved, "X11 move did not translate AT-SPI screen hit and bounds")
    print(
        "Native X11 movement translated screen geometry without changing local bounds",
        flush=True,
    )


def numeric_control(gallery):
    title = "PixelUI — Indicators"
    stepper = window_node(gallery, title, "Amount")
    progress = window_node(gallery, title, "Completion")
    initial = (
        Atspi.Value.get_minimum_value(stepper),
        Atspi.Value.get_maximum_value(stepper),
        Atspi.Value.get_minimum_increment(stepper),
        Atspi.Value.get_current_value(stepper),
    )
    if initial != (0, 100, 5, 35):
        raise RuntimeError(f"AT-SPI stepper bounds/value mismatch: {initial}")
    if not Atspi.Value.set_current_value(stepper, 60):
        raise RuntimeError("AT-SPI rejected the valid stepper value")
    wait_for(
        gallery,
        lambda: (
            Atspi.Value.get_current_value(stepper) == 60
            and Atspi.Value.get_current_value(progress) == 60
        ),
        "Stepper action did not update both retained values",
    )
    print(
        "External AT-SPI Value changed the stepper and its dependent progress indicator",
        flush=True,
    )


def selection_control(gallery):
    title = "PixelUI — Navigation"
    press(window_node(gallery, title, "Open details"))
    rows = window_node(gallery, title, "List")
    row = window_node(gallery, title, "FILE 0001")
    index = row.get_index_in_parent()
    if index < 0 or Atspi.Selection.get_n_selected_children(rows) != 0:
        raise RuntimeError("The file list did not expose the initial selection")
    if not Atspi.Selection.select_child(rows, index):
        raise RuntimeError("AT-SPI refused a visible list item")
    wait_for(
        gallery,
        lambda: Atspi.Selection.get_n_selected_children(rows) == 1,
        "No selected list row",
    )
    current = Atspi.Selection.get_selected_child(rows, 0)
    if current.get_name() != "FILE 0001" or not Atspi.Selection.is_child_selected(
        rows, index
    ):
        raise RuntimeError(
            "The selected item did not round-trip by stable row identity"
        )
    window_node(gallery, title, "2048 files · 1 selected")
    if not Atspi.Selection.deselect_child(rows, index):
        raise RuntimeError("AT-SPI refused to deselect the list item")
    window_node(gallery, title, "2048 files · 0 selected")
    print(
        "External AT-SPI Selection selected and deselected a retained virtual list row",
        flush=True,
    )


def table_body(table):
    children = (table.get_child_at_index(i) for i in range(table.get_child_count()))
    return [child for child in children if Atspi.Action.get_n_actions(child) > 0]


def table_wheel_control(
    gallery, env, native_window, *, retires_path=False, weston_kiosk=False
):
    title = "PixelUI — Table"
    table = window_node(gallery, title, "Table")
    first = wait_for(gallery, lambda: table_body(table), "No visible table rows")[0]
    initial_path = first.path
    space = Atspi.CoordType.WINDOW if weston_kiosk else Atspi.CoordType.SCREEN
    position = []
    if weston_kiosk:
        # This fixture makes one fullscreen, unscaled Weston client cover
        # the nested X11 output. Do not ask Wayland for desktop coordinates.
        viewport = Atspi.Component.get_extents(find_window(gallery, title), space)
        outer = dict(
            line.split("=", 1)
            for line in run(
                env, "getwindowgeometry", "--shell", native_window
            ).splitlines()
            if "=" in line
        )
        actual = (viewport.x, viewport.y, viewport.width, viewport.height)
        expected = (0, 0, int(outer["WIDTH"]), int(outer["HEIGHT"]))
        if actual != expected:
            raise RuntimeError(
                f"Kiosk viewport does not match the outer output: {actual} != {expected}"
            )
        position = ["--window", native_window]
    run(env, "windowraise", native_window)
    run(env, "windowfocus", "--sync", native_window)

    def move_to(target):
        bounds = Atspi.Component.get_extents(target, space)
        if bounds.width <= 0 or bounds.height <= 0:
            raise RuntimeError(
                "Visible table target has no actionable pointer geometry"
            )
        run(
            env,
            "mousemove",
            *position,
            str(bounds.x + bounds.width // 2),
            str(bounds.y + bounds.height // 2),
        )

    # A fullscreen table row can be wider than its populated columns. Aim at
    # a real cell instead of assuming the middle of the row is interactive.
    target = first.get_child_at_index(0) if weston_kiosk else first
    move_to(target)
    run(env, "click", "--repeat", "8", "--delay", "20", "5")
    wait_for(
        gallery,
        lambda: (
            (rows := table_body(table))
            and all(row.path != initial_path for row in rows)
        ),
        "Native wheel-down did not scroll the first table row out of view",
    )
    run(env, "click", "--repeat", "16", "--delay", "20", "4")
    if weston_kiosk:

        def top_cell():
            rows = table_body(table)
            return rows[0].get_child_at_index(0) if rows else None

        target = wait_for(
            gallery, top_cell, "No pointer target after the Wayland wheel-up"
        )
        move_to(target)
    if not retires_path:
        wait_for(
            gallery,
            lambda: (rows := table_body(table)) and rows[0].path == initial_path,
            "Native wheel-up did not restore the first table row",
        )
    run(env, "click", "1")
    window_node(gallery, title, "Selected row key 0")
    if retires_path:
        wait_for(
            gallery,
            lambda: (
                (rows := table_body(table))
                and rows[0].path != initial_path
                and rows[0].get_state_set().contains(Atspi.StateType.SELECTED)
            ),
            "The restored logical row did not get a fresh selected AT-SPI object",
        )
        try:
            accepted = Atspi.Action.do_action(first, 0)
        except GLib.Error:
            accepted = False
        if accepted:
            raise RuntimeError("A retired table row path still accepted an action")
    backend = "Wayland" if weston_kiosk else "X11"
    print(
        f"Native {backend} wheel and pointer click scrolled, restored and selected the same virtual row",
        flush=True,
    )


def table_control(gallery):
    title = "PixelUI — Table"
    table = window_node(gallery, title, "Table")
    header = window_node(gallery, title, "Name")

    def body():
        return table_body(table)

    row = wait_for(gallery, body, "Table has no actionable body rows")[0]
    press(row)
    window_node(gallery, title, "Selected row key 0")
    initial = Atspi.Component.get_extents(row, Atspi.CoordType.WINDOW)
    press(header)
    window_node(gallery, title, "Column 1 · Ascending")
    wait_for(
        gallery,
        lambda: (
            row in body() and row.get_state_set().contains(Atspi.StateType.SELECTED)
        ),
        "Selected table row lost its identity or selection when sorted",
    )
    moved = Atspi.Component.get_extents(row, Atspi.CoordType.WINDOW)
    if moved.height <= 0 or moved.y <= initial.y:
        raise RuntimeError(
            "Sorted selection did not move within the visible table viewport"
        )
    press(header)
    window_node(gallery, title, "Column 1 · Descending")
    wait_for(
        gallery,
        lambda: body()[:1] == [row],
        "Descending sort did not return the same row to the top",
    )
    print(
        "External AT-SPI sorted table headers and retained the visible selected row identity and bounds",
        flush=True,
    )


def table_keyboard_control(gallery, env, window):
    title = "PixelUI — Table"
    table = window_node(gallery, title, "Table")
    header = window_node(gallery, title, "Kind")

    def width():
        return Atspi.Component.get_extents(header, Atspi.CoordType.WINDOW).width

    run(env, "windowfocus", "--sync", window)
    run(env, "key", "--delay", "80", "Tab", "Down")
    window_node(gallery, title, "Selected row key 0")
    chosen = next(row for row in table_body(table) if row.get_state_set().contains(Atspi.StateType.SELECTED))
    before = width()
    run(env, "key", "Return")
    run(env, "keydown", "space", "key", "Right", "sleep", "1.1", "keyup", "space")
    window_node(gallery, title, "Selected row key 0")
    run(env, "key", "space")
    window_node(gallery, title, "Column 2 · Ascending")
    run(env, "key", "plus")
    wait_for(gallery, lambda: width() == before + 8, "Native + did not resize the focused header")
    run(env, "key", "minus")
    wait_for(gallery, lambda: width() == before, "Native - did not restore the column width")
    run(env, "key", "Down")
    wait_for(gallery, lambda: chosen in table_body(table) and chosen.get_state_set().contains(Atspi.StateType.SELECTED),
             "Header keyboard operations lost the original keyed selection")
    print("Native keys entered the header, sorted and resized a column, and returned to the same selection", flush=True)


def outline_control(gallery, key):
    title = "PixelUI — Outline"
    leaf = window_node(gallery, title, "File 01")
    press(leaf)
    window_node(gallery, title, "Selected key 1101")
    key("Left")
    window_node(gallery, title, "Selected key 1100")
    key("Left")
    window_node(gallery, title, "Collapsed 1100")
    window_node(gallery, title, "Folder 2")
    wait_for(
        gallery,
        lambda: find_named(find_window(gallery, title), "File 01") is None,
        "Collapsed leaf remained visible",
    )
    try:
        accepted = Atspi.Action.do_action(leaf, 0)
    except GLib.Error:
        accepted = False
    if accepted:
        raise RuntimeError("A retired outline leaf still accepted an action")
    key("Right")
    window_node(gallery, title, "Expanded 1100")
    press(window_node(gallery, title, "File 01"))
    window_node(gallery, title, "Selected key 1101")
    print(
        "External AT-SPI followed outline collapse/expand and rejected the retired leaf",
        flush=True,
    )


def exercise_calendar(gallery, env, reopens=1):
    hub = "PixelUI — Gallery"
    title = "PixelUI — Calendar"
    entry = window_node(gallery, hub, "Calendar & time")
    press(entry)
    window = wait_window(gallery, title, env)
    retired = []
    for _ in range(reopens):
        run(env, "windowfocus", "--sync", window)
        retired.append(calendar_transition(gallery, check_focus=True))

        send_wm_delete(window, env["DISPLAY"])
        wait_for(
            gallery,
            lambda: find_window(gallery, hub) and find_window(gallery, title) is None,
            "Closed calendar remains in the AX tree",
        )
        press(entry)
        window = wait_window(gallery, title, env)
        window_node(gallery, title, "Selected 2026-12-15 09:00")

    for stale_next in retired:
        try:
            accepted_stale = Atspi.Action.do_action(stale_next, 0)
        except GLib.Error:
            accepted_stale = False  # The closed surface's bus object is defunct.
        if accepted_stale:
            raise RuntimeError("Old calendar AX action was accepted after reopening")
    window_node(gallery, title, "2026-12")
    print(
        f"External AT-SPI focused Next, crossed the year boundary, and rejected stale actions after {reopens} calendar reopen(s)",
        flush=True,
    )
    return window


def calendar_transition(gallery, *, check_focus=False):
    def require(name):
        return window_node(gallery, "PixelUI — Calendar", name)

    selected = "Selected 2026-12-15 09:00"
    require(selected)
    next_month = require("Next")
    if next_month.get_role() != Atspi.Role.PUSH_BUTTON:
        raise RuntimeError("Calendar Next has the wrong AT-SPI role")
    if check_focus:
        if not Atspi.Component.grab_focus(next_month):
            raise RuntimeError("Calendar Next is not focusable")
        wait_for(
            gallery,
            lambda: next_month.get_state_set().contains(Atspi.StateType.FOCUSED),
            "Native Next focus was not published",
        )
    press(next_month)
    require("2027-01")
    require(selected)
    press(require("25"))
    require("Selected 2027-01-25 09:00")
    return next_month


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--calendar",
        action="store_true",
        help="Recheck dynamic calendar AX and close/reopen",
    )
    parser.add_argument(
        "--calendar-reopens",
        type=int,
        default=1,
        help="Repeat native Calendar closure and reject every retired AX action",
    )
    parser.add_argument(
        "--numeric",
        action="store_true",
        help="Verify native stepper and dependent progress values",
    )
    parser.add_argument(
        "--selection",
        action="store_true",
        help="Verify native virtual-list selection and deselection",
    )
    parser.add_argument(
        "--component",
        action="store_true",
        help="Verify AT-SPI Component geometry and hit testing",
    )
    parser.add_argument(
        "--relations",
        action="store_true",
        help="Verify live search-to-suggestions relations",
    )
    parser.add_argument(
        "--text",
        action="store_true",
        help="Verify Unicode document read/replace and password isolation",
    )
    parser.add_argument(
        "--line-edges",
        action="store_true",
        help="Verify native Home and Shift+End against the retained search selection",
    )
    parser.add_argument(
        "--table",
        action="store_true",
        help="Sort the real Gallery table and verify AX row identity",
    )
    parser.add_argument(
        "--table-keyboard", action="store_true", help="Verify header keyboard sort and resize on X11",
    )
    parser.add_argument(
        "--x11-wheel",
        action="store_true",
        help="Scroll the table with the native X11 wheel and select a row with the pointer",
    )
    parser.add_argument(
        "--wheel-retires-path",
        action="store_true",
        help="Require a fresh row path and stale-action rejection when testing GIO",
    )
    parser.add_argument(
        "--x11-move",
        action="store_true",
        help="Move the native X11 window and verify external screen extents and hit testing",
    )
    parser.add_argument(
        "--outline",
        action="store_true",
        help="Exercise native outline keys and external AX visibility",
    )
    parser.add_argument(
        "--trace-alloc",
        type=Path,
        help="preload the local glibc allocation counter in the Gallery only",
    )
    args = parser.parse_args()
    if not 1 <= args.calendar_reopens <= 64:
        parser.error("--calendar-reopens must be in 1..64")
    if args.calendar_reopens != 1 and not args.calendar:
        parser.error("--calendar-reopens requires --calendar")
    if args.wheel_retires_path and not args.x11_wheel:
        parser.error("--wheel-retires-path requires --x11-wheel")
    if not os.getenv("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run from dbus-run-session")
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1280x900x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as xvfb:
        try:
            display = xvfb.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display number")
            env = dict(os.environ, DISPLAY=":" + display, WINIT_UNIX_BACKEND="x11")
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(xvfb, env)
            os.environ["DISPLAY"] = env["DISPLAY"]
            set_enabled(env)
            Atspi.init()
            exercise(
                args.binary.resolve(strict=True),
                env,
                args.calendar,
                args.numeric,
                args.selection,
                args.component,
                args.relations,
                args.text,
                args.line_edges,
                args.calendar_reopens,
                args.table,
                args.outline,
                args.trace_alloc.resolve(strict=True) if args.trace_alloc else None,
                check_x11_wheel=args.x11_wheel,
                wheel_retires_path=args.wheel_retires_path,
                check_x11_move=args.x11_move,
                check_table_keyboard=args.table_keyboard,
            )
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
