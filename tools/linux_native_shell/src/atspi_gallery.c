/* GIO transport comparison for full retained Gallery trees. */
#include <gio/gio.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define BASE "/org/a11y/atspi/accessible"
#define ROOT BASE "/root"
#define CACHE_PATH "/org/a11y/atspi/cache"
#define ACC "org.a11y.atspi.Accessible"
#define APP "org.a11y.atspi.Application"
#define ACT "org.a11y.atspi.Action"
#define COMP "org.a11y.atspi.Component"
#define VALUE "org.a11y.atspi.Value"
#define SELECT "org.a11y.atspi.Selection"
#define TEXT "org.a11y.atspi.Text"
#define EDIT "org.a11y.atspi.EditableText"
#define CACHE "org.a11y.atspi.Cache"
#define ITEMS "a((so)(so)(so)iiassusau)"
#define M(n, body) "<method name='" n "'>" body "</method>"
#define IN(type) "<arg type='" type "' direction='in'/>"
#define OUT(type) "<arg type='" type "' direction='out'/>"
#define P(n, type, access)                                                     \
  "<property name='" n "' type='" type "' access='" access "'/>"
#define EMPTY (UINT64_MAX)

enum {
  ACTION = 1,
  COMPONENT = 2,
  APPLICATION = 4,
  NUMERIC = 8,
  SELECTION = 16,
  TEXT_FLAG = 32,
  EDIT_FLAG = 64
};
enum {
  ACCESS_IFACE,
  ACTION_IFACE,
  COMPONENT_IFACE,
  APPLICATION_IFACE,
  VALUE_IFACE,
  SELECTION_IFACE,
  TEXT_IFACE,
  EDIT_IFACE,
  CACHE_IFACE
};
enum {
  STATE_CHANGE,
  NAME_CHANGE,
  CHILD_CHANGE,
  REMOVE_CACHE,
  VALUE_CHANGE,
  SELECTION_CHANGE,
  TEXT_INSERT,
  TEXT_DELETE,
  TEXT_CARET,
  TEXT_SELECTION
};

// clang-format off
static const char xml[] = "<node>"
    "<interface name='" ACC "'>"
    P("Name", "s", "read") P("Description", "s", "read")
    P("Parent", "(so)", "read") P("ChildCount", "i", "read")
    P("Locale", "s", "read") P("AccessibleId", "s", "read")
    M("GetChildAtIndex", IN("i") OUT("(so)")) M("GetChildren", OUT("a(so)"))
    M("GetIndexInParent", OUT("i")) M("GetApplication", OUT("(so)"))
    M("GetRole", OUT("u")) M("GetRoleName", OUT("s"))
    M("GetLocalizedRoleName", OUT("s")) M("GetState", OUT("au"))
    M("GetInterfaces", OUT("as")) M("GetAttributes", OUT("a{ss}"))
    M("GetRelationSet", OUT("a(ua(so))")) "</interface>"
    "<interface name='" ACT "'>" P("NActions", "i", "read")
    M("DoAction", IN("i") OUT("b")) M("GetActions", OUT("a(sss)"))
    M("GetName", IN("i") OUT("s")) M("GetLocalizedName", IN("i") OUT("s"))
    M("GetDescription", IN("i") OUT("s")) M("GetKeyBinding", IN("i") OUT("s")) "</interface>"
    "<interface name='" COMP "'>" M("GrabFocus", OUT("b"))
    M("GetExtents", IN("u") OUT("(iiii)")) M("GetPosition", IN("u") OUT("i") OUT("i"))
    M("GetSize", OUT("i") OUT("i")) M("Contains", IN("i") IN("i") IN("u") OUT("b"))
    M("GetAccessibleAtPoint", IN("i") IN("i") IN("u") OUT("(so)")) M("GetLayer", OUT("u"))
    "</interface>"
    "<interface name='" APP "'>" P("Id", "i", "readwrite")
    P("ToolkitName", "s", "read") P("Version", "s", "read")
    P("AtspiVersion", "s", "read") "</interface>"
    "<interface name='" VALUE "'>" P("MinimumValue", "d", "read")
    P("MaximumValue", "d", "read") P("MinimumIncrement", "d", "read")
    P("CurrentValue", "d", "readwrite") "</interface>"
    "<interface name='" SELECT "'>" P("NSelectedChildren", "i", "read")
    M("GetSelectedChild", IN("i") OUT("(so)")) M("SelectChild", IN("i") OUT("b"))
    M("DeselectSelectedChild", IN("i") OUT("b")) M("IsChildSelected", IN("i") OUT("b"))
    M("DeselectChild", IN("i") OUT("b")) M("SelectAll", OUT("b")) M("ClearSelection", OUT("b"))
    "</interface>"
    "<interface name='" TEXT "'>" P("CharacterCount", "i", "read") P("CaretOffset", "i", "read")
    M("GetText", IN("i") IN("i") OUT("s")) M("GetNSelections", OUT("i"))
    M("GetSelection", IN("i") OUT("i") OUT("i")) "</interface>"
    "<interface name='" EDIT "'>" M("SetTextContents", IN("s") OUT("b")) "</interface>"
    "<interface name='" CACHE "'>" M("GetItems", OUT(ITEMS)) "</interface></node>";
// clang-format on

typedef struct {
  uint64_t parent, states;
  const uint64_t *children;
  size_t child_count;
  const char *title, *description, *action, *role_name;
  uint32_t role, interfaces;
  int32_t index;
  double numbers[4];
} Wire;

typedef void (*RelationSink)(void *, uint32_t, const uint64_t *, size_t);
typedef void (*TextSink)(void *, const char *);

typedef struct {
  const void *(*query)(const void *, uint64_t, Wire *);
  void (*release)(const void *);
  int (*act)(const void *, uint64_t, int);
  int (*rect)(const void *, uint64_t, uint32_t, int32_t *);
  uint64_t (*component)(const void *, uint64_t, uint32_t, uint32_t, int32_t,
                        int32_t);
  int (*set_value)(const void *, uint64_t, double);
  int (*selection)(const void *, uint64_t, uint32_t, int32_t, uint64_t *);
  void (*relations)(const void *, uint64_t, RelationSink, void *);
  int32_t (*text_measure)(const void *, uint32_t);
  void (*text_selection)(const void *, int32_t, int32_t *);
  void (*read_text)(const void *, int32_t, int32_t, TextSink, void *);
  int (*replace_text)(const void *, const char *);
} Hooks;

typedef struct {
  const void *cookie;
  const Hooks *hooks;
  GDBusConnection *bus;
  GDBusNodeInfo *schema;
  GVariant *desktop;
  GMainContext *context;
  GMainLoop *loop;
  GThread *thread;
  guint subtree, cache;
  gint app_id;
  gboolean embedding;
} Bus;

static uint64_t path_key(const char *segment) {
  if (!segment)
    return EMPTY;
  if (g_str_equal(segment, "root"))
    return 0;
  if (segment[0] != 'p' || segment[1] < '1' || segment[1] > '9')
    return EMPTY;
  char *end;
  uint64_t key = g_ascii_strtoull(segment + 1, &end, 10);
  return *end == '\0' && key ? key : EMPTY;
}

static uint64_t object_key(const char *path) {
  const char *segment = strrchr(path, '/');
  return path_key(segment ? segment + 1 : NULL);
}

static void object_path(char path[80], uint64_t key) {
  if (key == 0)
    g_strlcpy(path, ROOT, 80);
  else if (key == EMPTY)
    g_strlcpy(path, "/org/a11y/atspi/null", 80);
  else
    g_snprintf(path, 80, BASE "/p%" PRIu64, key);
}

static GVariant *ref(Bus *bus, uint64_t key) {
  char path[80];
  object_path(path, key);
  return g_variant_new(
      "(so)", key == EMPTY ? "" : g_dbus_connection_get_unique_name(bus->bus),
      path);
}

static GVariant *parent_ref(Bus *bus, uint64_t key, const Wire *wire) {
  return key == 0 && bus->desktop ? g_variant_ref(bus->desktop)
                                  : ref(bus, wire->parent);
}

static GVariant *states(const Wire *wire) {
  const guint32 flags[2] = {(guint32)wire->states,
                            (guint32)(wire->states >> 32)};
  return g_variant_new_fixed_array(G_VARIANT_TYPE_UINT32, flags, 2,
                                   sizeof(guint32));
}

static GVariant *interfaces(const Wire *wire) {
  const char *names[8] = {ACC};
  gssize count = 1;
  if (wire->interfaces & ACTION)
    names[count++] = ACT;
  if (wire->interfaces & COMPONENT)
    names[count++] = COMP;
  if (wire->interfaces & APPLICATION)
    names[count++] = APP;
  if (wire->interfaces & NUMERIC)
    names[count++] = VALUE;
  if (wire->interfaces & SELECTION)
    names[count++] = SELECT;
  if (wire->interfaces & TEXT_FLAG)
    names[count++] = TEXT;
  if (wire->interfaces & EDIT_FLAG)
    names[count++] = EDIT;
  return g_variant_new_strv(names, count);
}

static GVariant *property(GDBusConnection *connection, const gchar *sender,
                          const gchar *path, const gchar *iface,
                          const gchar *name, GError **error, gpointer data) {
  (void)connection;
  (void)sender;
  Bus *bus = data;
  uint64_t key = object_key(path);
  Wire wire;
  const void *record = bus->hooks->query(bus->cookie, key, &wire);
  if (!record) {
    g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_OBJECT,
                        "Accessible no longer exists");
    return NULL;
  }
  GVariant *out = NULL;
  if (g_str_equal(iface, ACT))
    out = g_variant_new_int32(1);
  else if (g_str_equal(iface, SELECT))
    out = g_variant_new_int32(
        bus->hooks->selection(bus->cookie, key, 0, 0, NULL));
  else if (g_str_equal(iface, TEXT))
    out = g_variant_new_int32(bus->hooks->text_measure(
        record, g_str_equal(name, "CharacterCount") ? 0 : 1));
  else if (g_str_equal(iface, APP)) {
    if (g_str_equal(name, "Id"))
      out = g_variant_new_int32(bus->app_id);
    else if (g_str_equal(name, "AtspiVersion"))
      out = g_variant_new_string("2.1");
    else if (g_str_equal(name, "Version"))
      out = g_variant_new_string("0.0.0");
    else
      out = g_variant_new_string("PixelUI");
  } else if (g_str_equal(iface, VALUE)) {
    const char *names[] = {"MinimumValue", "MaximumValue", "MinimumIncrement",
                           "CurrentValue"};
    for (unsigned i = 0; i < G_N_ELEMENTS(names); ++i)
      if (g_str_equal(name, names[i]))
        out = g_variant_new_double(wire.numbers[i]);
  } else if (g_str_equal(name, "Name"))
    out = g_variant_new_string(wire.title);
  else if (g_str_equal(name, "Description"))
    out = g_variant_new_string(wire.description);
  else if (g_str_equal(name, "ChildCount"))
    out = g_variant_new_int32((gint)wire.child_count);
  else if (g_str_equal(name, "Parent"))
    out = parent_ref(bus, key, &wire);
  else
    out = g_variant_new_string("");
  bus->hooks->release(record);
  if (!out)
    g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_PROPERTY,
                        "Unknown property");
  return out;
}

static gboolean set_property(GDBusConnection *connection, const gchar *sender,
                             const gchar *path, const gchar *iface,
                             const gchar *name, GVariant *value, GError **error,
                             gpointer data) {
  (void)connection;
  (void)sender;
  Bus *bus = data;
  if (g_str_equal(iface, VALUE) && g_str_equal(name, "CurrentValue")) {
    if (bus->hooks->set_value(bus->cookie, object_key(path),
                              g_variant_get_double(value)))
      return TRUE;
    g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_INVALID_ARGS,
                        "Numeric value rejected");
    return FALSE;
  }
  if (g_str_equal(path, ROOT) && g_str_equal(iface, APP) &&
      g_str_equal(name, "Id")) {
    bus->app_id = g_variant_get_int32(value);
    return TRUE;
  }
  g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_PROPERTY,
                      "Unknown writable property");
  return FALSE;
}

static GVariant *cache_items(Bus *bus) {
  GVariantBuilder entries;
  g_variant_builder_init(&entries, G_VARIANT_TYPE(ITEMS));
  g_autoptr(GArray) pending = g_array_new(FALSE, FALSE, sizeof(uint64_t));
  uint64_t root = 0;
  g_array_append_val(pending, root);
  for (guint i = 0; i < pending->len; ++i) {
    uint64_t key = g_array_index(pending, uint64_t, i);
    Wire wire;
    const void *record = bus->hooks->query(bus->cookie, key, &wire);
    if (!record)
      continue;
    g_variant_builder_add(&entries, "(@(so)@(so)@(so)ii@assus@au)",
                          ref(bus, key), ref(bus, 0),
                          parent_ref(bus, key, &wire), wire.index,
                          (gint)wire.child_count, interfaces(&wire), wire.title,
                          wire.role, wire.description, states(&wire));
    if (wire.child_count)
      g_array_append_vals(pending, wire.children, (guint)wire.child_count);
    bus->hooks->release(record);
  }
  return g_variant_new("(" ITEMS ")", &entries);
}

static GVariant *component(Bus *bus, uint64_t key, const char *name,
                           GVariant *args) {
  if (g_str_equal(name, "GrabFocus"))
    return g_variant_new("(b)", bus->hooks->act(bus->cookie, key, -1));
  if (g_str_equal(name, "GetLayer"))
    return g_variant_new(
        "(u)", (guint)bus->hooks->component(bus->cookie, key, 2, 0, 0, 0));
  guint coord = 1;
  gint x = 0, y = 0;
  if (g_str_equal(name, "Contains") ||
      g_str_equal(name, "GetAccessibleAtPoint")) {
    g_variant_get(args, "(iiu)", &x, &y, &coord);
    if (g_str_equal(name, "Contains"))
      return g_variant_new(
          "(b)", bus->hooks->component(bus->cookie, key, 0, coord, x, y) != 0);
    return g_variant_new(
        "(@(so))",
        ref(bus, bus->hooks->component(bus->cookie, key, 1, coord, x, y)));
  }
  if (!g_str_equal(name, "GetSize"))
    g_variant_get(args, "(u)", &coord);
  gint box[4] = {-1, -1, -1, -1};
  bus->hooks->rect(bus->cookie, key, coord, box);
  if (g_str_equal(name, "GetPosition"))
    return g_variant_new("(ii)", box[0], box[1]);
  if (g_str_equal(name, "GetSize"))
    return g_variant_new("(ii)", box[2], box[3]);
  return g_variant_new("((iiii))", box[0], box[1], box[2], box[3]);
}

static GVariant *selection(Bus *bus, uint64_t key, const char *name,
                           GVariant *args) {
  const char *names[] = {"GetSelectedChild",      "SelectChild",
                         "DeselectSelectedChild", "IsChildSelected",
                         "DeselectChild",         "SelectAll",
                         "ClearSelection"};
  for (unsigned i = 0; i < G_N_ELEMENTS(names); ++i) {
    if (!g_str_equal(name, names[i]))
      continue;
    gint index = 0;
    if (i < 5)
      g_variant_get(args, "(i)", &index);
    uint64_t child = EMPTY;
    gboolean accepted =
        bus->hooks->selection(bus->cookie, key, i + 1, index, &child);
    if (i == 0)
      return g_variant_new("(@(so))", ref(bus, child));
    return g_variant_new("(b)", accepted);
  }
  return NULL;
}

typedef struct {
  Bus *bus;
  GVariantBuilder *builder;
} RelationSet;

static void add_relation(void *data, uint32_t kind, const uint64_t *keys,
                         size_t count) {
  RelationSet *set = data;
  GVariantBuilder targets;
  g_variant_builder_init(&targets, G_VARIANT_TYPE("a(so)"));
  for (size_t i = 0; i < count; ++i)
    g_variant_builder_add_value(&targets, ref(set->bus, keys[i]));
  g_variant_builder_add(set->builder, "(ua(so))", kind, &targets);
}

static void save_text(void *data, const char *value) {
  *(GVariant **)data = g_variant_new("(s)", value);
}

static GVariant *text(Bus *bus, const void *record, const char *name,
                      GVariant *args) {
  if (g_str_equal(name, "GetNSelections"))
    return g_variant_new("(i)", bus->hooks->text_measure(record, 2));
  if (g_str_equal(name, "GetSelection")) {
    gint index, range[2];
    g_variant_get(args, "(i)", &index);
    bus->hooks->text_selection(record, index, range);
    return g_variant_new("(ii)", range[0], range[1]);
  }
  gint start, end;
  g_variant_get(args, "(ii)", &start, &end);
  GVariant *out = NULL;
  bus->hooks->read_text(record, start, end, save_text, &out);
  return out;
}

static void method(GDBusConnection *connection, const gchar *sender,
                   const gchar *path, const gchar *iface, const gchar *name,
                   GVariant *args, GDBusMethodInvocation *reply,
                   gpointer data) {
  (void)connection;
  (void)sender;
  Bus *bus = data;
  GVariant *out = NULL;
  if (g_str_equal(iface, CACHE) && g_str_equal(name, "GetItems")) {
    g_dbus_method_invocation_return_value(reply, cache_items(bus));
    return;
  }
  uint64_t key = object_key(path);
  Wire wire;
  const void *record = bus->hooks->query(bus->cookie, key, &wire);
  if (!record) {
    g_dbus_method_invocation_return_error_literal(
        reply, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_OBJECT,
        "Accessible no longer exists");
    return;
  }
  if (g_str_equal(iface, COMP))
    out = component(bus, key, name, args);
  else if (g_str_equal(iface, SELECT))
    out = selection(bus, key, name, args);
  else if (g_str_equal(iface, TEXT))
    out = text(bus, record, name, args);
  else if (g_str_equal(iface, EDIT)) {
    const char *value;
    g_variant_get(args, "(&s)", &value);
    out = g_variant_new("(b)", bus->hooks->replace_text(record, value));
  } else if (g_str_equal(iface, ACT)) {
    if (g_str_equal(name, "GetActions")) {
      GVariantBuilder actions;
      g_variant_builder_init(&actions, G_VARIANT_TYPE("a(sss)"));
      g_variant_builder_add(&actions, "(sss)", wire.action, "", "");
      out = g_variant_new("(a(sss))", &actions);
    } else {
      gint index;
      g_variant_get(args, "(i)", &index);
      if (g_str_equal(name, "DoAction"))
        out = g_variant_new(
            "(b)", index >= 0 && bus->hooks->act(bus->cookie, key, index));
      else
        out = g_variant_new(
            "(s)", index == 0 && (g_str_equal(name, "GetName") ||
                                  g_str_equal(name, "GetLocalizedName"))
                       ? wire.action
                       : "");
    }
  } else if (g_str_equal(name, "GetRole"))
    out = g_variant_new("(u)", wire.role);
  else if (g_str_equal(name, "GetRoleName") ||
           g_str_equal(name, "GetLocalizedRoleName"))
    out = g_variant_new("(s)", wire.role_name);
  else if (g_str_equal(name, "GetState"))
    out = g_variant_new("(@au)", states(&wire));
  else if (g_str_equal(name, "GetInterfaces"))
    out = g_variant_new("(@as)", interfaces(&wire));
  else if (g_str_equal(name, "GetApplication"))
    out = g_variant_new("(@(so))", ref(bus, 0));
  else if (g_str_equal(name, "GetIndexInParent"))
    out = g_variant_new("(i)", wire.index);
  else if (g_str_equal(name, "GetAttributes"))
    out = g_variant_new("(a{ss})", NULL);
  else if (g_str_equal(name, "GetRelationSet")) {
    GVariantBuilder relations;
    g_variant_builder_init(&relations, G_VARIANT_TYPE("a(ua(so))"));
    RelationSet set = {bus, &relations};
    bus->hooks->relations(bus->cookie, key, add_relation, &set);
    out = g_variant_new("(a(ua(so)))", &relations);
  } else if (g_str_equal(name, "GetChildAtIndex")) {
    gint index;
    g_variant_get(args, "(i)", &index);
    out = g_variant_new("(@(so))",
                        ref(bus, index >= 0 && (size_t)index < wire.child_count
                                     ? wire.children[index]
                                     : EMPTY));
  } else if (g_str_equal(name, "GetChildren")) {
    GVariantBuilder list;
    g_variant_builder_init(&list, G_VARIANT_TYPE("a(so)"));
    for (size_t i = 0; i < wire.child_count; ++i)
      g_variant_builder_add_value(&list, ref(bus, wire.children[i]));
    out = g_variant_new("(a(so))", &list);
  }
  bus->hooks->release(record);
  if (out)
    g_dbus_method_invocation_return_value(reply, out);
  else
    g_dbus_method_invocation_return_error_literal(
        reply, G_DBUS_ERROR,
        g_str_equal(iface, TEXT) ? G_DBUS_ERROR_INVALID_ARGS
                                 : G_DBUS_ERROR_UNKNOWN_METHOD,
        "Unimplemented method or invalid text range");
}

static const GDBusInterfaceVTable vtable = {.method_call = method,
                                            .get_property = property,
                                            .set_property = set_property};

static gchar **enumerate(GDBusConnection *connection, const gchar *sender,
                         const gchar *path, gpointer data) {
  (void)connection;
  (void)sender;
  (void)path;
  (void)data;
  // Paths are obtained through Accessible/Cache, not directory enumeration.
  return g_new0(gchar *, 1);
}

static GDBusInterfaceInfo **introspect(GDBusConnection *connection,
                                       const gchar *sender, const gchar *path,
                                       const gchar *node, gpointer data) {
  (void)connection;
  (void)sender;
  (void)path;
  Bus *bus = data;
  if (!node)
    return g_new0(GDBusInterfaceInfo *, 1);
  Wire wire;
  const void *record = bus->hooks->query(bus->cookie, path_key(node), &wire);
  if (!record)
    return NULL;
  GDBusInterfaceInfo **result = g_new0(GDBusInterfaceInfo *, 9);
  unsigned count = 0;
  result[count++] =
      g_dbus_interface_info_ref(bus->schema->interfaces[ACCESS_IFACE]);
  if (wire.interfaces & ACTION)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[ACTION_IFACE]);
  if (wire.interfaces & COMPONENT)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[COMPONENT_IFACE]);
  if (wire.interfaces & APPLICATION)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[APPLICATION_IFACE]);
  if (wire.interfaces & NUMERIC)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[VALUE_IFACE]);
  if (wire.interfaces & SELECTION)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[SELECTION_IFACE]);
  if (wire.interfaces & TEXT_FLAG)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[TEXT_IFACE]);
  if (wire.interfaces & EDIT_FLAG)
    result[count++] =
        g_dbus_interface_info_ref(bus->schema->interfaces[EDIT_IFACE]);
  bus->hooks->release(record);
  return result;
}

static const GDBusInterfaceVTable *
dispatch(GDBusConnection *connection, const gchar *sender, const gchar *path,
         const gchar *interface, const gchar *node, gpointer *out,
         gpointer data) {
  (void)connection;
  (void)sender;
  (void)path;
  (void)interface;
  (void)node;
  *out = data;
  return &vtable;
}

static const GDBusSubtreeVTable subtree = {
    .enumerate = enumerate, .introspect = introspect, .dispatch = dispatch};

static void embedded(GObject *connection, GAsyncResult *result, gpointer data) {
  Bus *bus = data;
  g_autoptr(GVariant) response = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(connection), result, NULL);
  if (response)
    g_variant_get(response, "(@(so))", &bus->desktop);
  bus->embedding = FALSE;
}

static gpointer run_loop(gpointer data) {
  g_main_loop_run(((Bus *)data)->loop);
  return NULL;
}

static gboolean stop_loop(gpointer data) {
  g_main_loop_quit(((Bus *)data)->loop);
  return G_SOURCE_REMOVE;
}

void pixelui_gallery_ax_close(Bus *bus) {
  if (bus->thread) {
    g_autoptr(GSource) source = g_idle_source_new();
    g_source_set_callback(source, stop_loop, bus, NULL);
    g_source_attach(source, bus->context);
    g_thread_join(bus->thread);
  }
  if (bus->subtree)
    g_dbus_connection_unregister_subtree(bus->bus, bus->subtree);
  if (bus->cache)
    g_dbus_connection_unregister_object(bus->bus, bus->cache);
  if (bus->bus)
    g_dbus_connection_close_sync(bus->bus, NULL, NULL);
  g_clear_object(&bus->bus);
  g_clear_pointer(&bus->desktop, g_variant_unref);
  g_clear_pointer(&bus->schema, g_dbus_node_info_unref);
  g_main_loop_unref(bus->loop);
  g_main_context_unref(bus->context);
  g_free(bus);
}

Bus *pixelui_gallery_ax_open(const void *cookie, const Hooks *hooks) {
  g_autoptr(GDBusConnection) session =
      g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
  if (!session)
    return NULL;
  g_autoptr(GVariant) address = g_dbus_connection_call_sync(
      session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress",
      NULL, G_VARIANT_TYPE("(s)"), G_DBUS_CALL_FLAGS_NONE, 1500, NULL, NULL);
  if (!address)
    return NULL;
  const gchar *url;
  g_variant_get(address, "(&s)", &url);
  Bus *bus = g_new0(Bus, 1);
  bus->cookie = cookie;
  bus->hooks = hooks;
  bus->app_id = -1;
  bus->context = g_main_context_new();
  bus->loop = g_main_loop_new(bus->context, FALSE);
  g_main_context_push_thread_default(bus->context);
  bus->bus = g_dbus_connection_new_for_address_sync(
      url,
      G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
          G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
      NULL, NULL, NULL);
  bus->schema = g_dbus_node_info_new_for_xml(xml, NULL);
  if (!bus->bus || !bus->schema)
    goto fail;
  g_dbus_connection_set_exit_on_close(bus->bus, FALSE);
  bus->subtree = g_dbus_connection_register_subtree(
      bus->bus, BASE, &subtree,
      G_DBUS_SUBTREE_FLAGS_DISPATCH_TO_UNENUMERATED_NODES, bus, NULL, NULL);
  bus->cache = g_dbus_connection_register_object(
      bus->bus, CACHE_PATH, bus->schema->interfaces[CACHE_IFACE], &vtable, bus,
      NULL, NULL);
  if (!bus->cache || !bus->subtree)
    goto fail;
  // The registry sets Application.Id during Embed; dispatch that round trip.
  bus->embedding = TRUE;
  g_dbus_connection_call(
      bus->bus, "org.a11y.atspi.Registry", ROOT, "org.a11y.atspi.Socket",
      "Embed", g_variant_new("(@(so))", ref(bus, 0)), G_VARIANT_TYPE("((so))"),
      G_DBUS_CALL_FLAGS_NONE, 2500, NULL, embedded, bus);
  while (bus->embedding)
    g_main_context_iteration(bus->context, TRUE);
  if (!bus->desktop)
    goto fail;
  g_main_context_pop_thread_default(bus->context);
  bus->thread = g_thread_new("pixelui-a11y", run_loop, bus);
  return bus;
fail:
  g_main_context_pop_thread_default(bus->context);
  pixelui_gallery_ax_close(bus);
  return NULL;
}

void pixelui_gallery_ax_changed(Bus *bus, uint64_t key, uint32_t kind,
                                const char *detail, int value, uint64_t child) {
  if (kind == REMOVE_CACHE) {
    g_dbus_connection_emit_signal(
        bus->bus, NULL, CACHE_PATH, CACHE, "RemoveAccessible",
        g_variant_new("(@(so))", ref(bus, key)), NULL);
    return;
  }
  char path[80];
  object_path(path, key);
  const char *signal = "StateChanged";
  GVariant *payload = NULL;
  gint detail2 = 0;
  switch (kind) {
  case NAME_CHANGE:
    signal = "PropertyChange";
    payload = g_variant_new_string(detail);
    detail = "accessible-name";
    break;
  case CHILD_CHANGE:
    signal = "ChildrenChanged";
    payload = ref(bus, child);
    break;
  case STATE_CHANGE:
    payload = g_variant_new_int32(0);
    break;
  case SELECTION_CHANGE:
    signal = "SelectionChanged";
    payload = g_variant_new_int32(0);
    break;
  case TEXT_INSERT:
  case TEXT_DELETE:
    signal = "TextChanged";
    payload = g_variant_new_string(detail);
    detail = kind == TEXT_INSERT ? "insert" : "delete";
    detail2 = (gint)child;
    break;
  case TEXT_CARET:
  case TEXT_SELECTION:
    signal = kind == TEXT_CARET ? "TextCaretMoved" : "TextSelectionChanged";
    payload = g_variant_new_int32(0);
    break;
  case VALUE_CHANGE: {
    double number;
    /* `child` carries f64 bits only for this event kind. */
    memcpy(&number, &child, sizeof(number));
    signal = "PropertyChange";
    payload = g_variant_new_double(number);
    detail = "accessible-value";
    break;
  }
  default:
    return;
  }
  g_dbus_connection_emit_signal(
      bus->bus, NULL, path, "org.a11y.atspi.Event.Object", signal,
      g_variant_new("(siiva{sv})", detail, value, detail2, payload, NULL),
      NULL);
}
