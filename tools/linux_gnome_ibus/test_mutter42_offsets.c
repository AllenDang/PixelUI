/* Compile this lab arithmetic test with pkg-config --cflags --libs glib-2.0. */
#include <glib.h>
#include <string.h>

#include "mutter42_offsets.inc"

int
main (void)
{
  const char *text = "前|한자|後";
  guint32 before = 0, after = 0;
  glong cursor = 0, anchor = 0;

  g_assert_true (probe_surrounding_offsets (text, 10, 4, &cursor, &anchor));
  g_assert_cmpint (cursor, ==, 4);
  g_assert_cmpint (anchor, ==, 2);
  g_assert_true (probe_surrounding_offsets ("A😀éZ", 5, 8, &cursor, &anchor));
  g_assert_cmpint (cursor, ==, 2);
  g_assert_cmpint (anchor, ==, 4);
  g_assert_false (probe_surrounding_offsets (text, 9, 10, &cursor, &anchor));
  g_assert_false (probe_surrounding_offsets (text, 10, 15, &cursor, &anchor));
  g_assert_false (probe_surrounding_offsets (text, -1, 0, &cursor, &anchor));
  g_assert_false (probe_surrounding_offsets ("\xFF", 0, 0, &cursor, &anchor));
  g_assert_false (probe_surrounding_offsets (NULL, 0, 0, &cursor, &anchor));

  g_assert_true (probe_delete_offsets (text, 10, 10, -2, 2, &before, &after));
  g_assert_cmpuint (before, ==, 6);
  g_assert_cmpuint (after, ==, 0);
  g_assert_true (probe_delete_offsets (text, 10, 10, 0, 2, &before, &after));
  g_assert_cmpuint (before, ==, 0);
  g_assert_cmpuint (after, ==, 4);
  g_assert_true (probe_delete_offsets (text, 10, 4, -3, 4, &before, &after));
  g_assert_cmpuint (before, ==, 1);
  g_assert_cmpuint (after, ==, 1);
  g_assert_true (probe_delete_offsets (text, 4, 10, -1, 4, &before, &after));
  g_assert_cmpuint (before, ==, 1);
  g_assert_cmpuint (after, ==, 1);
  g_assert_false (probe_delete_offsets (text, 10, 4, 0, 1, &before, &after));
  g_assert_false (probe_delete_offsets (text, 10, 10, 1, 1, &before, &after));
  g_assert_false (probe_delete_offsets (text, 10, 10, -5, 5, &before, &after));
  g_assert_false (probe_delete_offsets (text, 10, 10, -1, G_MAXUINT, &before, &after));
  g_assert_false (probe_delete_offsets (text, 10, 10, G_MININT, 1, &before, &after));
  g_print ("Checked caret/anchor units, reversed selection and invalid UTF-8/delete ranges\n");
  return 0;
}
