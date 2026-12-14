/* Local GNOME 42 lab backport: text-input-v3 bytes <-> Clutter characters.
 * The compositor passes only a committed snapshot; never index unchecked text.
 */
static gboolean
probe_surrounding_offsets (const char *text,
                           gint32      cursor,
                           gint32      anchor,
                           glong      *cursor_chars,
                           glong      *anchor_chars)
{
  gsize size;

  if (!text || cursor < 0 || anchor < 0 || !g_utf8_validate (text, -1, NULL))
    return FALSE;

  size = strlen (text);
  if (size > 4000 || (gsize) cursor > size || (gsize) anchor > size ||
      !g_utf8_validate (text, cursor, NULL) ||
      !g_utf8_validate (text, anchor, NULL))
    return FALSE;

  *cursor_chars = g_utf8_strlen (text, cursor);
  *anchor_chars = g_utf8_strlen (text, anchor);
  return TRUE;
}

static gboolean
probe_delete_offsets (const char *text,
                       gint32      cursor,
                       gint32      anchor,
                       gint        offset,
                       guint       length,
                       guint32    *before,
                       guint32    *after)
{
  glong cursor_chars, anchor_chars;
  gint64 start_char, end_char;
  const char *start, *end;

  if (!probe_surrounding_offsets (text, cursor, anchor,
                                  &cursor_chars, &anchor_chars))
    return FALSE;

  /* Wayland deletes around the selection, not an arbitrary disjoint span. */
  start_char = (gint64) cursor_chars + offset;
  end_char = start_char + length;
  if (length == 0 || start_char < 0 || end_char > g_utf8_strlen (text, -1) ||
      start_char > MIN (cursor_chars, anchor_chars) ||
      end_char < MAX (cursor_chars, anchor_chars))
    return FALSE;

  start = g_utf8_offset_to_pointer (text, start_char);
  end = g_utf8_offset_to_pointer (text, end_char);
  *before = (text + MIN (cursor, anchor)) - start;
  *after = end - (text + MAX (cursor, anchor));
  return TRUE;
}
