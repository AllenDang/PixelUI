"""Patch only a disposable Mutter 42.9 source copy for the Wayland/IBus probe."""

import argparse
from pathlib import Path

from patch_winit import Patch

SOURCE = "wayland/meta-wayland-text-input.c"


def stage(root):
    if not (root.parent / ".pixelui-mutter42-experiment").is_file():
        raise ValueError("prepare an isolated Mutter 42.9 source copy first")
    p = Patch(root)
    helpers = Path(__file__).with_name("mutter42_offsets.inc").read_text(encoding="utf-8")
    p.replace(SOURCE, "struct _MetaWaylandTextInput\n{", '''typedef struct
{
  char *text;
  gint32 cursor;
  gint32 anchor;
} ProbeSurrounding;

struct _MetaWaylandTextInput
{''')
    p.replace(SOURCE, '''  struct
  {
    char *text;
    uint32_t cursor;
    uint32_t anchor;
  } surrounding;''', '''  /* A protocol setter is pending until commit; an IME sees committed text only. */
  ProbeSurrounding surrounding;
  ProbeSurrounding pending_surrounding;''')
    p.replace(SOURCE, "static void\nmeta_wayland_text_input_focus_request_surrounding", helpers + "\nstatic void\nmeta_wayland_text_input_focus_request_surrounding")
    p.replace(SOURCE, '''  clutter_input_focus_set_surrounding (focus,
\t\t\t\t       text_input->surrounding.text,
\t\t\t\t       text_input->surrounding.cursor,
                                       text_input->surrounding.anchor);''', '''  if (text_input->surrounding.text)
    {
      glong cursor, anchor;

      if (probe_surrounding_offsets (text_input->surrounding.text,
                                    text_input->surrounding.cursor,
                                    text_input->surrounding.anchor,
                                    &cursor, &anchor))
        clutter_input_focus_set_surrounding (focus, text_input->surrounding.text,
                                             cursor, anchor);
    }''')
    p.replace(SOURCE, '''  before_length = ABS (MIN (offset, 0));
  after_length = MAX (0, offset + len);
  g_warn_if_fail (ABS (offset) <= len);''', '''  if (!probe_delete_offsets (text_input->surrounding.text,
                             text_input->surrounding.cursor,
                             text_input->surrounding.anchor,
                             offset, len, &before_length, &after_length))
    return;''')
    p.replace(SOURCE, '''      text_input->surface = NULL;
    }

  if (surface)''', '''      text_input->surface = NULL;
    }

  g_clear_pointer (&text_input->surrounding.text, g_free);
  g_clear_pointer (&text_input->pending_surrounding.text, g_free);

  if (surface)''')
    p.replace(SOURCE, '''  g_free (text_input->surrounding.text);
  text_input->surrounding.text = g_strdup (text);
  text_input->surrounding.cursor = cursor;
  text_input->surrounding.anchor = anchor;''', '''  glong cursor_chars, anchor_chars;

  if (!text_input->surface || !text_input->surface->resource ||
      wl_resource_get_client (text_input->surface->resource) != client)
    return;

  g_clear_pointer (&text_input->pending_surrounding.text, g_free);
  if (probe_surrounding_offsets (text, cursor, anchor, &cursor_chars, &anchor_chars))
    {
      text_input->pending_surrounding.text = g_strdup (text);
      text_input->pending_surrounding.cursor = cursor;
      text_input->pending_surrounding.anchor = anchor;
    }''')
    p.replace(SOURCE, '''  g_clear_pointer (&text_input->surrounding.text, g_free);
  text_input->content_type_hint''', '''  g_clear_pointer (&text_input->pending_surrounding.text, g_free);
  text_input->content_type_hint''')
    p.replace(SOURCE, '''  if (text_input->surface == NULL)
    return;

  input_method''', '''  if (!text_input->surface || !text_input->surface->resource ||
      wl_resource_get_client (text_input->surface->resource) != client)
    return;

  input_method''')
    p.replace(SOURCE, '''      text_input->pending_state & META_WAYLAND_PENDING_STATE_ENABLED)
    {
      if (text_input->enabled)''', '''      text_input->pending_state & META_WAYLAND_PENDING_STATE_ENABLED)
    {
      g_clear_pointer (&text_input->surrounding.text, g_free);
      if (text_input->enabled)''')
    p.replace(SOURCE, '''      clutter_input_focus_set_surrounding (text_input->input_focus,
                                           text_input->surrounding.text,
                                           text_input->surrounding.cursor,
                                           text_input->surrounding.anchor);''', '''      g_free (text_input->surrounding.text);
      text_input->surrounding = text_input->pending_surrounding;
      text_input->pending_surrounding = (ProbeSurrounding) { 0 };
      meta_wayland_text_input_focus_request_surrounding (focus);''')
    p.replace(SOURCE, '''  g_clear_pointer (&text_input->surrounding.text, g_free);
  g_free (text_input);''', '''  g_clear_pointer (&text_input->surrounding.text, g_free);
  g_clear_pointer (&text_input->pending_surrounding.text, g_free);
  g_free (text_input);''')
    p.write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="disposable Mutter 42.9 copy")
    stage(parser.parse_args().source)
