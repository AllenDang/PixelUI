/* FileChooser transport for the private native Gallery comparison. */
#include <gio/gio.h>
#include <string.h>

#define PORTAL "org.freedesktop.portal.Desktop"
#define DESKTOP "/org/freedesktop/portal/desktop"
#define REQUEST "org.freedesktop.portal.Request"
#define CHOOSER "org.freedesktop.portal.FileChooser"
#define DAEMON "org.freedesktop.DBus"
#define DAEMON_PATH "/org/freedesktop/DBus"
#define CALL_MS 5000
#define PATH_LIMIT (1024 * 1024)

typedef struct {
  GMainLoop *loop;
  const gchar *owner;
  const gchar *path;
  GVariant *reply;
  gboolean lost;
} Wait;

static void response(GDBusConnection *bus, const gchar *sender,
                     const gchar *path, const gchar *iface, const gchar *name,
                     GVariant *parameters, gpointer data) {
  (void)bus;
  (void)iface;
  (void)name;
  Wait *wait = data;
  if (wait->path && !wait->reply && !wait->lost &&
      g_strcmp0(sender, wait->owner) == 0 && g_str_equal(path, wait->path) &&
      g_variant_is_of_type(parameters, G_VARIANT_TYPE("(ua{sv})"))) {
    wait->reply = g_variant_ref(parameters);
    g_main_loop_quit(wait->loop);
  }
}

static void owner_changed(GDBusConnection *bus, const gchar *sender,
                          const gchar *path, const gchar *iface,
                          const gchar *name, GVariant *parameters,
                          gpointer data) {
  (void)bus;
  (void)sender;
  (void)path;
  (void)iface;
  (void)name;
  Wait *wait = data;
  if (!g_variant_is_of_type(parameters, G_VARIANT_TYPE("(sss)")))
    return;
  const gchar *service, *old, *next;
  g_variant_get(parameters, "(&s&s&s)", &service, &old, &next);
  if (g_str_equal(service, PORTAL) && g_str_equal(old, wait->owner) &&
      !g_str_equal(old, next)) {
    wait->lost = TRUE;
    g_main_loop_quit(wait->loop);
  }
}

static void closed(GDBusConnection *bus, gboolean peer, GError *error,
                   gpointer data) {
  (void)bus;
  (void)peer;
  (void)error;
  Wait *wait = data;
  wait->lost = TRUE;
  g_main_loop_quit(wait->loop);
}

static GVariant *get_owner(GDBusConnection *bus) {
  return g_dbus_connection_call_sync(
      bus, DAEMON, DAEMON_PATH, DAEMON, "GetNameOwner",
      g_variant_new("(s)", PORTAL), G_VARIANT_TYPE("(s)"),
      G_DBUS_CALL_FLAGS_NONE, CALL_MS, NULL, NULL);
}

static gchar *pick_on_context(GMainContext *context, const gchar *parent,
                              const gchar *title, const gchar *suggestion,
                              gboolean *accepted) {
  g_autofree gchar *address =
      g_dbus_address_get_for_bus_sync(G_BUS_TYPE_SESSION, NULL, NULL);
  if (!address)
    return NULL;
  // Keep the unique sender and signal-dispatch context private to this request.
  g_autoptr(GDBusConnection) bus = g_dbus_connection_new_for_address_sync(
      address,
      G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
          G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
      NULL, NULL, NULL);
  if (!bus)
    return NULL;
  g_dbus_connection_set_exit_on_close(bus, FALSE);
  g_autoptr(GVariant) owner_reply = get_owner(bus);
  if (!owner_reply) {
    g_autoptr(GVariant) started = g_dbus_connection_call_sync(
        bus, DAEMON, DAEMON_PATH, DAEMON, "StartServiceByName",
        g_variant_new("(su)", PORTAL, 0u), G_VARIANT_TYPE("(u)"),
        G_DBUS_CALL_FLAGS_NONE, CALL_MS, NULL, NULL);
    if (!started)
      return NULL;
    owner_reply = get_owner(bus);
    if (!owner_reply)
      return NULL;
  }
  const gchar *owner;
  g_variant_get(owner_reply, "(&s)", &owner);
  if (!g_dbus_is_unique_name(owner))
    return NULL;

  g_autoptr(GMainLoop) loop = g_main_loop_new(context, FALSE);
  Wait wait = {.loop = loop, .owner = owner};
  // Subscribe before calling: even a Response emitted before the method reply
  // queues on our private context. Match the returned handle at dispatch time
  // rather than guessing a path or dropping older portals' returned handles.
  const guint response_id = g_dbus_connection_signal_subscribe(
      bus, owner, REQUEST, "Response", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE,
      response, &wait, NULL);
  const guint owner_id = g_dbus_connection_signal_subscribe(
      bus, DAEMON, DAEMON, "NameOwnerChanged", DAEMON_PATH, PORTAL,
      G_DBUS_SIGNAL_FLAGS_NONE, owner_changed, &wait, NULL);
  const gulong closed_id =
      g_signal_connect(bus, "closed", G_CALLBACK(closed), &wait);
  GVariantBuilder options;
  g_variant_builder_init(&options, G_VARIANT_TYPE_VARDICT);
  g_autofree gchar *token = g_uuid_string_random();
  g_strdelimit(token, "-", '_');
  g_variant_builder_add(&options, "{sv}", "handle_token",
                        g_variant_new_string(token));
  g_variant_builder_add(&options, "{sv}", "modal", g_variant_new_boolean(TRUE));
  if (suggestion)
    g_variant_builder_add(&options, "{sv}", "current_name",
                          g_variant_new_string(suggestion));
  else
    g_variant_builder_add(&options, "{sv}", "multiple",
                          g_variant_new_boolean(FALSE));
  g_autoptr(GError) call_error = NULL;
  g_autoptr(GVariant) request = g_dbus_connection_call_sync(
      bus, owner, DESKTOP, CHOOSER, suggestion ? "SaveFile" : "OpenFile",
      g_variant_new("(ssa{sv})", parent, title, &options),
      G_VARIANT_TYPE("(o)"), G_DBUS_CALL_FLAGS_NONE, CALL_MS, NULL,
      &call_error);
  if (request) {
    g_variant_get(request, "(&o)", &wait.path);
    // Do not open a second picker after a portal accepted the dialog, even if
    // it was canceled, the owner went away or the response supplied no path.
    *accepted = TRUE;
    if (!g_dbus_connection_is_closed(bus))
      g_main_loop_run(loop);
  } else if (g_error_matches(call_error, G_IO_ERROR, G_IO_ERROR_TIMED_OUT) ||
             g_error_matches(call_error, G_DBUS_ERROR, G_DBUS_ERROR_NO_REPLY)) {
    // The picker may have opened even though the transport lost its reply.
    // A second chooser would race that UI, so do not fall back in this case.
    *accepted = TRUE;
  }
  g_signal_handler_disconnect(bus, closed_id);
  g_dbus_connection_signal_unsubscribe(bus, response_id);
  g_dbus_connection_signal_unsubscribe(bus, owner_id);
  g_autoptr(GVariant) reply = wait.reply;
  if (!reply)
    return NULL;
  guint32 code;
  g_autoptr(GVariant) results = NULL;
  g_variant_get(reply, "(u@a{sv})", &code, &results);
  if (code != 0)
    return NULL;
  g_autoptr(GVariant) uris =
      g_variant_lookup_value(results, "uris", G_VARIANT_TYPE_STRING_ARRAY);
  if (!uris || g_variant_n_children(uris) != 1)
    return NULL;
  const gchar *uri;
  g_variant_get_child(uris, 0, "&s", &uri);
  return strlen(uri) <= PATH_LIMIT ? g_strdup(uri) : NULL;
}

static gchar *zenity(const gchar *title, const gchar *suggestion) {
  g_autofree gchar *caption = g_strconcat("--title=", title, NULL);
  g_autofree gchar *name =
      suggestion ? g_strconcat("--filename=", suggestion, NULL) : NULL;
  const gchar *args[] = {"zenity",
                         "--no-markup",
                         "--file-selection",
                         caption,
                         suggestion ? "--save" : NULL,
                         "--confirm-overwrite",
                         name,
                         NULL};
  g_autoptr(GSubprocess) process = g_subprocess_newv(
      args, G_SUBPROCESS_FLAGS_STDOUT_PIPE | G_SUBPROCESS_FLAGS_STDERR_SILENCE,
      NULL);
  if (!process)
    return NULL;
  GInputStream *output = g_subprocess_get_stdout_pipe(process);
  g_autoptr(GString) data = g_string_new(NULL);
  char block[4096];
  for (;;) {
    gssize n = g_input_stream_read(output, block, sizeof(block), NULL, NULL);
    if (!n)
      break;
    if (n < 0 || data->len + (gsize)n > PATH_LIMIT ||
        memchr(block, '\0', (size_t)n)) {
      g_subprocess_force_exit(process);
      g_subprocess_wait(process, NULL, NULL);
      return NULL;
    }
    g_string_append_len(data, block, n);
  }
  if (!g_subprocess_wait_check(process, NULL, NULL))
    return NULL;
  if (data->len && data->str[data->len - 1] == '\n')
    g_string_truncate(data, data->len - 1);
  return data->len ? g_string_free(g_steal_pointer(&data), FALSE) : NULL;
}

/* Owns the returned NUL-terminated bytes, released with g_free by Rust. */
gchar *pixelui_gallery_choose(const gchar *parent, const gchar *title,
                              const gchar *suggestion, gboolean *is_uri) {
  g_autoptr(GMainContext) context = g_main_context_new();
  g_main_context_push_thread_default(context);
  gboolean accepted = FALSE;
  gchar *result =
      pick_on_context(context, parent, title, suggestion, &accepted);
  g_main_context_pop_thread_default(context);
  *is_uri = accepted;
  return accepted ? result : zenity(title, suggestion);
}
