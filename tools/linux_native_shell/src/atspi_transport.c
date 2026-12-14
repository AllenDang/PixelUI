/* Development-only GIO provider for the native shell fixture. No GTK. */
#include <gio/gio.h>
#include <glib-unix.h>
#include <string.h>

#define ACC "org.a11y.atspi.Accessible"
#define APP "org.a11y.atspi.Application"
#define ACTION "org.a11y.atspi.Action"
#define CACHE "org.a11y.atspi.Cache"
#define CACHE_ITEMS "a((so)(so)(so)iiassusau)"
#define BASE "/org/a11y/atspi/accessible/"
#define REGISTRY "org.a11y.atspi.Registry"
#define SOCKET "org.a11y.atspi.Socket"

static const char *const paths[] = {BASE "root", BASE "probe_window",
                                    BASE "probe_toggle"};
static const char *const names[] = {"PixelUI native shell experiment",
                                    "PixelUI native shell probe",
                                    "Toggle probe"};

static const char xml[] =
    "<node><interface name='" ACC "'>"
    "<property name='Name' type='s' access='read'/>"
    "<property name='Description' type='s' access='read'/>"
    "<property name='Parent' type='(so)' access='read'/>"
    "<property name='ChildCount' type='i' access='read'/>"
    "<property name='Locale' type='s' access='read'/>"
    "<method name='GetChildAtIndex'><arg type='i' direction='in'/><arg "
    "type='(so)' direction='out'/></method>"
    "<method name='GetChildren'><arg type='a(so)' direction='out'/></method>"
    "<method name='GetApplication'><arg type='(so)' direction='out'/></method>"
    "<method name='GetRole'><arg type='u' direction='out'/></method>"
    "<method name='GetState'><arg type='au' direction='out'/></method>"
    "<method name='GetInterfaces'><arg type='as' direction='out'/></method>"
    "</interface><interface name='" APP "'>"
    "<property name='Id' type='i' access='readwrite'/>"
    "<property name='ToolkitName' type='s' access='read'/>"
    "<property name='Version' type='s' access='read'/>"
    "<property name='AtspiVersion' type='s' access='read'/>"
    "</interface><interface name='" ACTION "'>"
    "<property name='NActions' type='i' access='read'/>"
    "<method name='GetActions'><arg type='a(sss)' direction='out'/></method>"
    "<method name='DoAction'><arg type='i' direction='in'/><arg type='b' "
    "direction='out'/></method>"
    "</interface><interface name='" CACHE "'>"
    "<method name='GetItems'><arg type='" CACHE_ITEMS
    "' direction='out'/></method>"
    "</interface></node>";

typedef struct ProbeAx ProbeAx;
typedef struct {
  ProbeAx *owner;
  unsigned index;
} Node;
struct ProbeAx {
  GDBusConnection *bus;
  GVariant *desktop;
  GDBusNodeInfo *schema;
  guint ids[6];
  guint x_source;
  Node nodes[3];
  int id;
  unsigned requested;
  gboolean checked;
  gboolean focused;
  gboolean embedded;
  gboolean embed_done;
};

static GVariant *reference(ProbeAx *ax, unsigned index) {
  if (index >= G_N_ELEMENTS(paths))
    return g_variant_new("(so)", "", BASE "null");
  return g_variant_new("(so)", g_dbus_connection_get_unique_name(ax->bus),
                       paths[index]);
}

static guint role(unsigned index) {
  const guint roles[] = {75, 23, 62}; /* application, frame, toggle button */
  return roles[index];
}

static GVariant *states(ProbeAx *ax, unsigned index) {
  guint32 flags[2] = {1u << 8, 0}; /* Enabled */
  if (index == 2) {
    flags[0] |= 1u << 11; /* Focusable */
    if (ax->checked)
      flags[0] |= 1u << 4;
    if (ax->focused)
      flags[0] |= 1u << 12;
  }
  return g_variant_new_fixed_array(G_VARIANT_TYPE_UINT32, flags, 2,
                                   sizeof(guint32));
}

static GVariant *interfaces(unsigned index) {
  const gchar *ifaces[] = {ACC, index == 0 ? APP : ACTION, NULL};
  return g_variant_new_strv(ifaces, index == 1 ? 1 : 2);
}

static GVariant *parent(ProbeAx *ax, unsigned index) {
  if (index > 0)
    return reference(ax, index - 1);
  if (ax->desktop)
    return g_variant_ref(ax->desktop);
  return reference(ax, 3);
}

static GVariant *property(GDBusConnection *bus, const gchar *sender,
                          const gchar *path, const gchar *interface,
                          const gchar *name, GError **error, gpointer data) {
  (void)bus;
  (void)sender;
  (void)path;
  (void)error;
  Node *n = data;
  if (g_str_equal(interface, ACTION))
    return g_variant_new_int32(1);
  if (g_str_equal(interface, APP)) {
    if (g_str_equal(name, "Id"))
      return g_variant_new_int32(n->owner->id);
    if (g_str_equal(name, "AtkVersion") || g_str_equal(name, "AtspiVersion"))
      return g_variant_new_string("2.1");
    if (g_str_equal(name, "Version"))
      return g_variant_new_string("0.0.0");
    return g_variant_new_string("PixelUI experiment");
  }
  if (g_str_equal(name, "Name"))
    return g_variant_new_string(names[n->index]);
  if (g_str_equal(name, "Parent"))
    return parent(n->owner, n->index);
  if (g_str_equal(name, "ChildCount"))
    return g_variant_new_int32(n->index < 2);
  return g_variant_new_string("");
}

static gboolean set_property(GDBusConnection *bus, const gchar *sender,
                             const gchar *path, const gchar *interface,
                             const gchar *name, GVariant *value, GError **error,
                             gpointer data) {
  (void)bus;
  (void)sender;
  (void)path;
  (void)error;
  Node *n = data;
  if (!g_str_equal(interface, APP) || !g_str_equal(name, "Id"))
    return FALSE;
  n->owner->id = g_variant_get_int32(value);
  return TRUE;
}

static void method(GDBusConnection *bus, const gchar *sender, const gchar *path,
                   const gchar *interface, const gchar *name, GVariant *params,
                   GDBusMethodInvocation *reply, gpointer data) {
  (void)bus;
  (void)sender;
  (void)path;
  Node *n = data;
  ProbeAx *ax = n->owner;
  GVariant *out = NULL;
  if (g_str_equal(interface, ACTION) && g_str_equal(name, "DoAction")) {
    gint index;
    g_variant_get(params, "(i)", &index);
    gboolean accepted = index == 0 && ax->requested < 32;
    if (accepted)
      ++ax->requested;
    out = g_variant_new("(b)", accepted);
  } else if (g_str_equal(interface, ACTION) &&
             g_str_equal(name, "GetActions")) {
    GVariantBuilder entries;
    g_variant_builder_init(&entries, G_VARIANT_TYPE("a(sss)"));
    g_variant_builder_add(&entries, "(sss)", "click",
                          "Toggle the retained button", "");
    out = g_variant_new("(a(sss))", &entries);
  } else if (g_str_equal(interface, CACHE) && g_str_equal(name, "GetItems")) {
    GVariantBuilder entries;
    g_variant_builder_init(&entries, G_VARIANT_TYPE(CACHE_ITEMS));
    for (unsigned i = 0; i < G_N_ELEMENTS(paths); ++i) {
      g_variant_builder_add(&entries, "(@(so)@(so)@(so)ii@assus@au)",
                            reference(ax, i), reference(ax, 0), parent(ax, i),
                            i == 0 ? -1 : 0, i < 2, interfaces(i), names[i],
                            role(i), "", states(ax, i));
    }
    out = g_variant_new("(" CACHE_ITEMS ")", &entries);
  } else if (g_str_equal(name, "GetRole")) {
    out = g_variant_new("(u)", role(n->index));
  } else if (g_str_equal(name, "GetState")) {
    out = g_variant_new("(@au)", states(ax, n->index));
  } else if (g_str_equal(name, "GetInterfaces")) {
    out = g_variant_new("(@as)", interfaces(n->index));
  } else if (g_str_equal(name, "GetApplication")) {
    out = g_variant_new("(@(so))", reference(ax, 0));
  } else if (g_str_equal(name, "GetChildAtIndex")) {
    gint index;
    g_variant_get(params, "(i)", &index);
    out =
        g_variant_new("(@(so))", reference(ax, index == 0 ? n->index + 1 : 3));
  } else if (g_str_equal(name, "GetChildren")) {
    GVariantBuilder children;
    g_variant_builder_init(&children, G_VARIANT_TYPE("a(so)"));
    if (n->index < 2)
      g_variant_builder_add_value(&children, reference(ax, n->index + 1));
    out = g_variant_new("(a(so))", &children);
  }
  if (out)
    g_dbus_method_invocation_return_value(reply, out);
  else
    g_dbus_method_invocation_return_error_literal(reply, G_DBUS_ERROR,
                                                  G_DBUS_ERROR_UNKNOWN_METHOD,
                                                  "Unsupported by probe");
}

static const GDBusInterfaceVTable vtable = {.method_call = method,
                                            .get_property = property,
                                            .set_property = set_property};

static void finish_embed(GObject *connection, GAsyncResult *result,
                         gpointer data) {
  ProbeAx *ax = data;
  g_autoptr(GVariant) reply = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(connection), result, NULL);
  if (reply) {
    g_variant_get(reply, "(@(so))", &ax->desktop);
    ax->embedded = TRUE;
  }
  ax->embed_done = TRUE;
}

static gboolean x_ready(gint fd, GIOCondition flags, gpointer data) {
  (void)fd;
  (void)flags;
  (void)data;
  return G_SOURCE_CONTINUE; /* Rust drains Xlib, GLib only wakes the loop. */
}

void probe_ax_free(ProbeAx *ax) {
  if (ax->x_source)
    g_source_remove(ax->x_source);
  if (ax->bus) {
    for (unsigned i = 0; i < G_N_ELEMENTS(ax->ids); ++i)
      if (ax->ids[i])
        g_dbus_connection_unregister_object(ax->bus, ax->ids[i]);
    g_dbus_connection_close_sync(ax->bus, NULL, NULL);
    g_object_unref(ax->bus);
  }
  g_clear_pointer(&ax->desktop, g_variant_unref);
  g_clear_pointer(&ax->schema, g_dbus_node_info_unref);
  g_free(ax);
}

ProbeAx *probe_ax_open(int x_fd) {
  g_autoptr(GDBusConnection) session =
      g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
  if (!session)
    return NULL;
  g_autoptr(GVariant) address = g_dbus_connection_call_sync(
      session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress",
      NULL, G_VARIANT_TYPE("(s)"), G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
  if (!address)
    return NULL;
  const gchar *url;
  g_variant_get(address, "(&s)", &url);
  ProbeAx *ax = g_new0(ProbeAx, 1);
  ax->bus = g_dbus_connection_new_for_address_sync(
      url,
      G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
          G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
      NULL, NULL, NULL);
  ax->schema = g_dbus_node_info_new_for_xml(xml, NULL);
  if (!ax->bus || !ax->schema)
    goto fail;
  for (unsigned i = 0; i < G_N_ELEMENTS(paths); ++i) {
    ax->nodes[i] = (Node){ax, i};
    ax->ids[i] = g_dbus_connection_register_object(
        ax->bus, paths[i], ax->schema->interfaces[0], &vtable, &ax->nodes[i],
        NULL, NULL);
    if (!ax->ids[i])
      goto fail;
  }
  ax->ids[3] = g_dbus_connection_register_object(
      ax->bus, paths[0], ax->schema->interfaces[1], &vtable, &ax->nodes[0],
      NULL, NULL);
  ax->ids[4] = g_dbus_connection_register_object(
      ax->bus, paths[2], ax->schema->interfaces[2], &vtable, &ax->nodes[2],
      NULL, NULL);
  ax->ids[5] = g_dbus_connection_register_object(
      ax->bus, "/org/a11y/atspi/cache", ax->schema->interfaces[3], &vtable,
      &ax->nodes[0], NULL, NULL);
  if (!ax->ids[3] || !ax->ids[4] || !ax->ids[5])
    goto fail;
  /* Dispatch Id property writes while the registry is handling Embed. */
  g_dbus_connection_call(ax->bus, REGISTRY, paths[0], SOCKET, "Embed",
                         g_variant_new("(@(so))", reference(ax, 0)),
                         G_VARIANT_TYPE("((so))"), G_DBUS_CALL_FLAGS_NONE, 3000,
                         NULL, finish_embed, ax);
  while (!ax->embed_done)
    g_main_context_iteration(NULL, TRUE);
  if (!ax->embedded)
    goto fail;
  ax->x_source = g_unix_fd_add(x_fd, G_IO_IN, x_ready, NULL);
  return ax;
fail:
  probe_ax_free(ax);
  return NULL;
}

unsigned probe_ax_dispatch(ProbeAx *ax, int may_block) {
  if (!ax->requested)
    g_main_context_iteration(NULL, may_block != 0);
  unsigned requested = ax->requested;
  ax->requested = 0;
  return requested;
}

static void state_changed(ProbeAx *ax, const char *name, gboolean *state,
                          gboolean on) {
  if (*state == on)
    return;
  *state = on;
  GVariantBuilder properties;
  g_variant_builder_init(&properties, G_VARIANT_TYPE("a{sv}"));
  g_dbus_connection_emit_signal(
      ax->bus, NULL, paths[2], "org.a11y.atspi.Event.Object", "StateChanged",
      g_variant_new("(siiva{sv})", name, on, 0, g_variant_new_int32(0),
                    &properties),
      NULL);
}

void probe_ax_update(ProbeAx *ax, int checked, int focused) {
  state_changed(ax, "checked", &ax->checked, checked != 0);
  state_changed(ax, "focused", &ax->focused, focused != 0);
}
