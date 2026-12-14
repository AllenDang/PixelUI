#!/usr/bin/python3
"""Disposable GTK entry using IBus directly, a control for GNOME's IME bridge."""

import os
from importlib import import_module
from pathlib import Path

import gi

# This program runs only against the probe session's IBus address file.
assert Path("/.dockerenv").is_file()
bus_file = next(path for path in (Path.home() / ".config/ibus/bus").iterdir() if path.is_file())
address = next(line.partition("=")[2] for line in bus_file.read_text().splitlines() if line.startswith("IBUS_ADDRESS="))
assert address.startswith("unix:")
os.environ.update(IBUS_ADDRESS=address, GTK_IM_MODULE="ibus", GDK_BACKEND="wayland", G_DBUS_DEBUG="message")
gi.require_version("Gtk", "3.0")
Gtk = import_module("gi.repository.Gtk")

Gtk.Settings.get_default().set_property("gtk-entry-select-on-focus", False)
window = Gtk.Window(title="GTK IBus control")
window.set_default_size(430, 260)
window.connect("destroy", Gtk.main_quit)
entry = Gtk.Entry()
entry.set_text("前|한자|後")
entry.set_halign(Gtk.Align.CENTER)
entry.set_valign(Gtk.Align.CENTER)
entry.connect("notify::cursor-position", lambda w, _: print(f"GTK caret {w.get_position()}", flush=True))
entry.connect("changed", lambda w: print(f'GTK committed "{w.get_text()}"', flush=True))
window.add(entry)
window.show_all()
entry.grab_focus()
entry.set_position(4)
Gtk.main()
