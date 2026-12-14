/* Fixture only: count membership in Xlib's IME key path, never key data.
 * The smoke runner preloads this only for its test Gallery on private Xvfb.
 */
#include <X11/Xlib.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <stdlib.h>
#include <unistd.h>

static void record(char route) {
    const char *path = getenv("PIXELUI_XIM_ROUTE_AUDIT");
    if (!path)
        return;
    int fd = open(path, O_WRONLY | O_APPEND | O_CLOEXEC);
    if (fd == -1)
        _exit(98);
    if (write(fd, &route, 1) != 1 || close(fd) != 0)
        _exit(98);
}

Bool XFilterEvent(XEvent *event, Window window) {
    Bool (*next)(XEvent *, Window) = dlsym(RTLD_NEXT, "XFilterEvent");
    if (!next)
        _exit(98);
    if (event->type == KeyPress || event->type == KeyRelease)
        record('F');
    return next(event, window);
}

int Xutf8LookupString(XIC ic, XKeyPressedEvent *event, char *buffer, int len,
                     KeySym *keysym, Status *status) {
    int (*next)(XIC, XKeyPressedEvent *, char *, int, KeySym *, Status *) =
        dlsym(RTLD_NEXT, "Xutf8LookupString");
    if (!next)
        _exit(98);
    record('L');
    return next(ic, event, buffer, len, keysym, status);
}
