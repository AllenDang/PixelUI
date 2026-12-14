/* Development-only input-method-v2 peer for a disposable native Wayland seat.
 * Generate input-method-v2.h and input-method-v2.c with wayland-scanner.
 * This peer only accepts fixed fixture commands and never grabs keys. */
#include <errno.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <wayland-client.h>

#include "input-method-v2.h"

struct Context {
  bool active, valid;
  char text[4001];
  uint32_t cursor, anchor;
};

struct Peer {
  struct wl_seat *seat;
  struct zwp_input_method_manager_v2 *manager;
  struct zwp_input_method_v2 *method;
  struct Context pending, current;
  uint32_t serial;
  uint32_t held_serial;
  bool holding, sent_late;
  bool unavailable;
};

static void activate(void *data, struct zwp_input_method_v2 *method) {
  (void)method;
  ((struct Peer *)data)->pending = (struct Context){.active = true};
}

static void deactivate(void *data, struct zwp_input_method_v2 *method) {
  (void)method;
  ((struct Peer *)data)->pending = (struct Context){0};
}

static void surrounding(void *data, struct zwp_input_method_v2 *method,
                        const char *text, uint32_t cursor, uint32_t anchor) {
  (void)method;
  struct Context *ctx = &((struct Peer *)data)->pending;
  const size_t len = strlen(text);
  ctx->valid = len < sizeof(ctx->text) && cursor <= len && anchor <= len;
  if (ctx->valid) {
    memcpy(ctx->text, text, len + 1);
    ctx->cursor = cursor;
    ctx->anchor = anchor;
  }
}

static void change_cause(void *data, struct zwp_input_method_v2 *method,
                         uint32_t cause) {
  (void)data;
  (void)method;
  (void)cause;
}

static void content_type(void *data, struct zwp_input_method_v2 *method,
                         uint32_t hint, uint32_t purpose) {
  (void)data;
  (void)method;
  (void)hint;
  (void)purpose;
}

static void done(void *data, struct zwp_input_method_v2 *method) {
  (void)method;
  struct Peer *peer = data;
  ++peer->serial;
  peer->current = peer->pending;
  const struct Context *ctx = &peer->current;
  if (ctx->active && ctx->valid) {
    printf("context: %u %u [%s]\n", ctx->cursor, ctx->anchor, ctx->text);
    fflush(stdout);
  }
}

static void unavailable(void *data, struct zwp_input_method_v2 *method) {
  (void)method;
  ((struct Peer *)data)->unavailable = true;
}

static const struct zwp_input_method_v2_listener input_listener = {
    .activate = activate,
    .deactivate = deactivate,
    .surrounding_text = surrounding,
    .text_change_cause = change_cause,
    .content_type = content_type,
    .done = done,
    .unavailable = unavailable,
};

static void global(void *data, struct wl_registry *registry, uint32_t id,
                   const char *interface, uint32_t version) {
  struct Peer *peer = data;
  if (!version)
    return;
  if (!peer->seat && strcmp(interface, wl_seat_interface.name) == 0)
    peer->seat = wl_registry_bind(registry, id, &wl_seat_interface, 1);
  if (!peer->manager &&
      strcmp(interface, zwp_input_method_manager_v2_interface.name) == 0)
    peer->manager = wl_registry_bind(registry, id,
                                     &zwp_input_method_manager_v2_interface, 1);
}

static void remove_global(void *data, struct wl_registry *registry,
                          uint32_t id) {
  (void)data;
  (void)registry;
  (void)id;
}

static const struct wl_registry_listener registry_listener = {global,
                                                              remove_global};

static bool command(struct Peer *peer, char cmd) {
  const struct Context *ctx = &peer->current;
  if (!ctx->active || !ctx->valid || ctx->cursor != ctx->anchor)
    return false;
  const char *text;
  switch (cmd) {
  case 'h':
    if (ctx->cursor != 6 || strcmp(ctx->text, "Aé前後Z") != 0)
      return false;
    peer->holding = true;
    peer->held_serial = peer->serial;
    printf("held activation serial: %u\n", peer->held_serial);
    fflush(stdout);
    return true;
  case 'l':
    if (!peer->holding || peer->held_serial == peer->serial || ctx->cursor != 0 ||
        ctx->text[0] != '\0')
      return false;
    peer->holding = false;
    peer->sent_late = true;
    zwp_input_method_v2_commit_string(peer->method, "pixelui-old-activation");
    zwp_input_method_v2_commit(peer->method, peer->held_serial);
    return true;
  case 'f':
    if (!peer->sent_late ||
        (ctx->text[0] != '\0' && strcmp(ctx->text, "pixelui-old-activation") != 0))
      return false;
    peer->sent_late = false;
    text = "新界";
    break;
  case 's':
    if (ctx->cursor != 0 || ctx->text[0] != '\0')
      return false;
    text = "Aé前後Z";
    break;
  case 'd':
    if (ctx->cursor != 6 || strcmp(ctx->text, "Aé前後Z") != 0)
      return false;
    zwp_input_method_v2_delete_surrounding_text(peer->method, 3, 3);
    zwp_input_method_v2_commit(peer->method, peer->serial);
    return true;
  case 'r':
    if (ctx->cursor != 6 || strcmp(ctx->text, "Aé前後Z") != 0)
      return false;
    zwp_input_method_v2_delete_surrounding_text(peer->method, 3, 3);
    text = "界";
    break;
  case 'x':
    if (ctx->cursor != 6 || strcmp(ctx->text, "Aé界Z") != 0)
      return false;
    /* This offset is inside the three-byte character 界. */
    zwp_input_method_v2_delete_surrounding_text(peer->method, 1, 0);
    text = "must not insert";
    break;
  default:
    return false;
  }
  zwp_input_method_v2_commit_string(peer->method, text);
  zwp_input_method_v2_commit(peer->method, peer->serial);
  return true;
}

static int serve(struct wl_display *display, struct Peer *peer) {
  struct pollfd fds[] = {{.fd = wl_display_get_fd(display)},
                         {.fd = STDIN_FILENO, .events = POLLIN}};
  while (!peer->unavailable) {
    while (wl_display_prepare_read(display) != 0) {
      if (wl_display_dispatch_pending(display) < 0)
        return 1;
    }
    fds[0].events = POLLIN;
    if (wl_display_flush(display) < 0) {
      if (errno != EAGAIN) {
        wl_display_cancel_read(display);
        return 1;
      }
      fds[0].events |= POLLOUT;
    }
    int ready;
    do {
      ready = poll(fds, 2, -1);
    } while (ready < 0 && errno == EINTR);
    if (ready > 0 && (fds[0].revents & POLLIN)) {
      if (wl_display_read_events(display) < 0 ||
          wl_display_dispatch_pending(display) < 0)
        return 1;
    } else {
      wl_display_cancel_read(display);
    }
    if (ready < 0 || (fds[0].revents & (POLLERR | POLLHUP | POLLNVAL)))
      return 1;
    if (fds[1].revents & (POLLIN | POLLHUP)) {
      char cmd;
      const ssize_t got = read(STDIN_FILENO, &cmd, 1);
      if (!got)
        return 0;
      if (got < 0 || !command(peer, cmd)) {
        fputs("replacement peer: command did not match the committed context\n",
              stderr);
        return 1;
      }
      if (cmd == 'l') {
        /* A compositor-side barrier; the Python fixture also requires a
         * fresh commit to reach the app on its own connection. */
        if (wl_display_roundtrip(display) < 0)
          return 1;
        puts("late activation roundtrip complete");
        fflush(stdout);
      }
    }
  }
  return 1;
}

int main(void) {
  struct wl_display *display = wl_display_connect(NULL);
  if (!display)
    return 1;
  struct Peer peer = {0};
  struct wl_registry *registry = wl_display_get_registry(display);
  wl_registry_add_listener(registry, &registry_listener, &peer);
  int status = 1;
  if (wl_display_roundtrip(display) >= 0 && peer.seat && peer.manager) {
    peer.method =
        zwp_input_method_manager_v2_get_input_method(peer.manager, peer.seat);
    zwp_input_method_v2_add_listener(peer.method, &input_listener, &peer);
    status = serve(display, &peer);
    zwp_input_method_v2_destroy(peer.method);
  } else {
    fputs("replacement peer: no native input-method-v2 seat\n", stderr);
  }
  if (peer.manager)
    zwp_input_method_manager_v2_destroy(peer.manager);
  if (peer.seat)
    wl_seat_destroy(peer.seat);
  wl_registry_destroy(registry);
  wl_display_disconnect(display);
  return status;
}
