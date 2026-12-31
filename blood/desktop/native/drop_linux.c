// Xdnd v3–5 through a private proxy. Blood keeps sole ownership of the
// window connection and its event queue. The proxy fd wakes the same runner.
#define _POSIX_C_SOURCE 200809L
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

extern uint64_t blood_ui_watch_fd(uint64_t host, int32_t fd, uint32_t event_kind);
extern uint64_t blood_ui_rearm_fd(uint64_t watch);
extern uint64_t blood_ui_unwatch_fd(uint64_t watch);
extern size_t gnsscope_linux_uris(const char *text, uint8_t *out, size_t cap);

enum Atom {
    PID, CLIENTS, AWARE, PROXY, ENTER, POSITION, STATUS, LEAVE, DROP, FINISHED,
    TYPES, SELECTION, COPY, URI, PAYLOAD, ATOMS
};
static const char *const names[ATOMS] = {
    "_NET_WM_PID", "_NET_CLIENT_LIST", "XdndAware", "XdndProxy", "XdndEnter",
    "XdndPosition", "XdndStatus", "XdndLeave", "XdndDrop", "XdndFinished",
    "XdndTypeList", "XdndSelection", "XdndActionCopy", "text/uri-list", "_GNSSCOPE_FILES"
};

static struct {
    xcb_connection_t *c;
    xcb_window_t main, proxy, source;
    xcb_atom_t atoms[ATOMS];
    uint64_t watch;
    uint32_t version, time;
    bool offered, over, waiting;
} d;

static xcb_get_property_reply_t *property(xcb_window_t w, xcb_atom_t key, xcb_atom_t type, uint32_t words) {
    return xcb_get_property_reply(d.c, xcb_get_property(d.c, false, w, key, type, 0, words), NULL);
}

static bool matches(xcb_window_t w, xcb_atom_t key, xcb_atom_t type, const void *value, size_t n) {
    xcb_get_property_reply_t *p = property(w, key, type, (uint32_t)((n + 3) / 4));
    bool ok = p && p->type == type && !p->bytes_after && xcb_get_property_value_length(p) == (int)n &&
              !memcmp(xcb_get_property_value(p), value, n);
    free(p);
    return ok;
}

// The public Blood handle is not an XID. Only inspect the title of a window
// with this process's PID and host. EWMH lists clients even behind WM frames.
static xcb_window_t lookup(const xcb_window_t *ids, int count) {
    char host[256] = {0};
    if (gethostname(host, sizeof(host) - 1)) return XCB_NONE;
    xcb_get_property_cookie_t cookies[1024];
    if (count > 1024) count = 1024;
    for (int i = 0; i < count; ++i)
        cookies[i] = xcb_get_property(d.c, false, ids[i], d.atoms[PID], XCB_ATOM_CARDINAL, 0, 1);
    xcb_window_t result = XCB_NONE;
    for (int i = 0; i < count; ++i) {
        xcb_get_property_reply_t *p = xcb_get_property_reply(d.c, cookies[i], NULL);
        if (p && p->type == XCB_ATOM_CARDINAL && p->format == 32 && p->value_len == 1 &&
            *(uint32_t *)xcb_get_property_value(p) == (uint32_t)getpid() &&
            matches(ids[i], XCB_ATOM_WM_CLIENT_MACHINE, XCB_ATOM_STRING, host, strlen(host)) &&
            matches(ids[i], XCB_ATOM_WM_NAME, XCB_ATOM_STRING, "GNSScope", 8)) result = ids[i];
        free(p);
    }
    return result;
}

static xcb_window_t main_window(xcb_window_t root) {
    xcb_window_t result = XCB_NONE;
    xcb_get_property_reply_t *clients = property(root, d.atoms[CLIENTS], XCB_ATOM_WINDOW, 1024);
    if (clients && clients->type == XCB_ATOM_WINDOW && clients->format == 32)
        result = lookup(xcb_get_property_value(clients), (int)clients->value_len);
    free(clients);
    if (result) return result;
    xcb_query_tree_reply_t *tree = xcb_query_tree_reply(d.c, xcb_query_tree(d.c, root), NULL);
    if (tree) result = lookup(xcb_query_tree_children(tree), xcb_query_tree_children_length(tree));
    free(tree);
    return result;
}

static void detach(void) {
    if (!d.c) return;
    if (d.watch) blood_ui_unwatch_fd(d.watch);
    if (d.proxy && matches(d.main, d.atoms[PROXY], XCB_ATOM_WINDOW, &d.proxy, sizeof(d.proxy))) {
        // The UI and proxy use separate connections. Wait for the server to
        // retire the properties before the runner can destroy the window or
        // a replacement target can check it for an existing registration.
        xcb_delete_property(d.c, d.main, d.atoms[AWARE]);
        xcb_void_cookie_t last = xcb_delete_property_checked(d.c, d.main, d.atoms[PROXY]);
        free(xcb_request_check(d.c, last));
    }
    xcb_disconnect(d.c);
    memset(&d, 0, sizeof(d));
}

static void set(xcb_window_t id, enum Atom name, xcb_atom_t type, uint32_t value) {
    xcb_change_property(d.c, XCB_PROP_MODE_REPLACE, id, d.atoms[name], type, 32, 1, &value);
}

void gnsscope_x11_attach(uint64_t host) {
    detach();
    const char *display = getenv("DISPLAY");
    if (!host || !display || !*display) return;
    int screen = 0;
    d.c = xcb_connect(NULL, &screen);
    if (!d.c || xcb_connection_has_error(d.c)) { detach(); return; }
    xcb_screen_iterator_t it = xcb_setup_roots_iterator(xcb_get_setup(d.c));
    for (int i = 0; i < screen && it.rem; ++i) xcb_screen_next(&it);
    if (!it.rem) { detach(); return; }
    xcb_window_t root = it.data->root;
    xcb_intern_atom_cookie_t cookies[ATOMS];
    for (int i = 0; i < ATOMS; ++i) cookies[i] = xcb_intern_atom(d.c, false, (uint16_t)strlen(names[i]), names[i]);
    for (int i = 0; i < ATOMS; ++i) {
        xcb_intern_atom_reply_t *a = xcb_intern_atom_reply(d.c, cookies[i], NULL);
        if (!a) { detach(); return; }
        d.atoms[i] = a->atom;
        free(a);
    }
    d.main = main_window(root);
    if (!d.main) { detach(); return; } // Includes native Wayland windows.
    for (int i = AWARE; i <= PROXY; ++i) {
        xcb_get_property_reply_t *p = property(d.main, d.atoms[i], XCB_ATOM_ANY, 0);
        bool available = p && p->type == XCB_NONE;
        free(p);
        if (!available) { detach(); return; }
    }
    d.watch = blood_ui_watch_fd(host, xcb_get_file_descriptor(d.c), 0);
    if (!d.watch) { detach(); return; }
    d.proxy = xcb_generate_id(d.c);
    xcb_create_window(d.c, 0, d.proxy, root, 0, 0, 1, 1, 0, XCB_WINDOW_CLASS_INPUT_ONLY, XCB_COPY_FROM_PARENT, 0, NULL);
    set(d.proxy, PROXY, XCB_ATOM_WINDOW, d.proxy);
    set(d.proxy, AWARE, XCB_ATOM_ATOM, 5);
    set(d.main, PROXY, XCB_ATOM_WINDOW, d.proxy);
    set(d.main, AWARE, XCB_ATOM_ATOM, 5);
    xcb_flush(d.c);
}

static void reply(enum Atom kind, bool accept) {
    xcb_client_message_event_t e = {0};
    e.response_type = XCB_CLIENT_MESSAGE;
    e.format = 32;
    e.window = d.source;
    e.type = d.atoms[kind];
    e.data.data32[0] = d.main;
    if (kind == STATUS || d.version >= 5) {
        e.data.data32[1] = (kind == STATUS ? 2u : 0u) | (accept ? 1u : 0u);
        e.data.data32[kind == STATUS ? 4 : 2] = accept ? d.atoms[COPY] : XCB_NONE;
    }
    xcb_send_event(d.c, false, d.source, 0, (const char *)&e);
}

static void finish(bool ok) {
    reply(FINISHED, ok);
    d.waiting = d.over = d.offered = false;
    d.source = XCB_NONE;
}

static bool offers_files(const uint32_t *v) {
    if (!(v[1] & 1)) return v[2] == d.atoms[URI] || v[3] == d.atoms[URI] || v[4] == d.atoms[URI];
    xcb_get_property_reply_t *p = property(d.source, d.atoms[TYPES], XCB_ATOM_ATOM, 256);
    bool found = false;
    if (p && p->type == XCB_ATOM_ATOM && p->format == 32) {
        const xcb_atom_t *types = xcb_get_property_value(p);
        for (uint32_t i = 0; i < p->value_len; ++i) if (types[i] == d.atoms[URI]) found = true;
    }
    free(p);
    return found;
}

static void message(const xcb_client_message_event_t *e, bool enabled) {
    const uint32_t *v = e->data.data32;
    if (e->format != 32 || !v[0] || (e->window != d.main && e->window != d.proxy)) return;
    if (e->type == d.atoms[ENTER]) {
        if (d.waiting) finish(false);
        d.source = v[0];
        d.version = v[1] >> 24;
        d.offered = enabled && d.version >= 3 && offers_files(v);
        d.over = false;
    } else if (v[0] == d.source && !d.waiting) {
        if (e->type == d.atoms[LEAVE]) {
            d.source = XCB_NONE;
            d.over = d.offered = false;
        } else if (e->type == d.atoms[POSITION]) {
            d.over = enabled && d.offered;
            reply(STATUS, d.over);
        } else if (e->type == d.atoms[DROP]) {
            if (!enabled || !d.over) { finish(false); return; }
            d.over = false;
            d.waiting = true;
            d.time = v[2];
            xcb_delete_property(d.c, d.proxy, d.atoms[PAYLOAD]);
            xcb_convert_selection(d.c, d.proxy, d.atoms[SELECTION], d.atoms[URI], d.atoms[PAYLOAD], d.time);
        }
    }
}

static size_t selection(const xcb_selection_notify_event_t *e, uint8_t *out, size_t cap) {
    if (!d.waiting || e->requestor != d.proxy || e->selection != d.atoms[SELECTION] ||
        e->target != d.atoms[URI] || (d.time && e->time != d.time)) return 0;
    size_t used = 0;
    if (e->property == d.atoms[PAYLOAD]) {
        xcb_get_property_reply_t *p = property(d.proxy, e->property, d.atoms[URI], 24576);
        if (p && p->type == d.atoms[URI] && p->format == 8 && !p->bytes_after && p->value_len) {
            size_t n = p->value_len;
            char *text = malloc(n + 1);
            if (text) {
                memcpy(text, xcb_get_property_value(p), n);
                text[n] = 0;
                if (!memchr(text, 0, n)) used = gnsscope_linux_uris(text, out, cap);
                free(text);
            }
        }
        free(p);
        xcb_delete_property(d.c, d.proxy, e->property);
    }
    finish(used != 0);
    return used;
}

uint64_t gnsscope_drop_poll(uint64_t mode, uint8_t *out, size_t cap) {
    if (mode == 2) { detach(); return 0; }
    if (!d.c) return 0;
    bool enabled = (mode & 1) != 0;
    if (!enabled) {
        if (d.waiting) finish(false);
        d.over = d.offered = false;
    }
    size_t used = 0;
    xcb_generic_event_t *event;
    while ((event = xcb_poll_for_event(d.c)) != NULL) {
        uint8_t type = event->response_type & 127;
        if (type == XCB_CLIENT_MESSAGE) message((const xcb_client_message_event_t *)event, enabled && !used);
        else if (type == XCB_SELECTION_NOTIFY && !used) used = selection((const xcb_selection_notify_event_t *)event, out, cap);
        free(event);
    }
    xcb_flush(d.c);
    if (xcb_connection_has_error(d.c) || !blood_ui_rearm_fd(d.watch)) detach();
    return used ? used + 2 : (uint64_t)d.over;
}
