// Xdnd source for the private display in blood_panels_linux.sh. The target
// is the actual Blood window. It must offer copy and leave the files alone.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xcb/xcb.h>

static xcb_connection_t *c;
static xcb_window_t source, target, proxy;
static xcb_atom_t uri, selection, copy;

static xcb_atom_t atom(const char *s) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, (uint16_t)strlen(s), s), NULL);
    assert(r);
    xcb_atom_t a = r->atom;
    free(r);
    return a;
}

static uint32_t word(xcb_window_t w, const char *name, xcb_atom_t type) {
    xcb_get_property_reply_t *p = xcb_get_property_reply(c, xcb_get_property(c, 0, w, atom(name), type, 0, 1), NULL);
    assert(p);
    uint32_t value = p->type == type && p->format == 32 && p->value_len == 1 ? *(uint32_t *)xcb_get_property_value(p) : 0;
    free(p);
    return value;
}

static xcb_generic_event_t *next(uint8_t kind) {
    xcb_flush(c);
    for (;;) {
        xcb_generic_event_t *e = xcb_wait_for_event(c);
        assert(e && e->response_type);
        if ((e->response_type & 127) == kind) return e;
        free(e);
    }
}

static void send(const char *type, uint32_t flags, uint32_t data) {
    xcb_client_message_event_t e = {0};
    e.response_type = XCB_CLIENT_MESSAGE;
    e.format = 32;
    e.window = target;
    e.type = atom(type);
    e.data.data32[0] = source;
    e.data.data32[1] = flags;
    e.data.data32[2] = data;
    if (!strcmp(type, "XdndPosition")) e.data.data32[4] = copy;
    xcb_send_event(c, 0, proxy, 0, (const char *)&e);
}

static void expect(const char *type, int accepted, unsigned action) {
    xcb_client_message_event_t *e = (xcb_client_message_event_t *)next(XCB_CLIENT_MESSAGE);
    assert(e->type == atom(type) && e->window == source && e->data.data32[0] == target);
    assert((int)(e->data.data32[1] & 1) == accepted && e->data.data32[action] == (accepted ? copy : XCB_NONE));
    free(e);
}

static void offer(xcb_atom_t type, int more, int accept) {
    send("XdndEnter", (5u << 24) | (uint32_t)more, type);
    send("XdndPosition", 0, (301u << 16) | 232u);
    expect("XdndStatus", accept, 4);
}

static void drop(const char *text, uint32_t length, int accept) {
    offer(XCB_ATOM_STRING, 1, 1);
    send("XdndDrop", 0, XCB_CURRENT_TIME);
    xcb_selection_request_event_t *req = (xcb_selection_request_event_t *)next(XCB_SELECTION_REQUEST);
    assert(req->selection == selection && req->target == uri && req->requestor == proxy);
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, proxy, req->property, uri, 8, length, text);
    xcb_selection_notify_event_t note = {0};
    note.response_type = XCB_SELECTION_NOTIFY;
    note.requestor = proxy;
    note.time = req->time;
    note.selection = selection;
    note.target = uri;
    note.property = req->property;
    xcb_send_event(c, 0, proxy, 0, (const char *)&note);
    free(req);
    expect("XdndFinished", accept, 2);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    target = (xcb_window_t)strtoul(argv[1], NULL, 10);
    c = xcb_connect(NULL, NULL);
    assert(c && !xcb_connection_has_error(c));
    uint32_t events = XCB_EVENT_MASK_PROPERTY_CHANGE | XCB_EVENT_MASK_STRUCTURE_NOTIFY;
    xcb_change_window_attributes(c, target, XCB_CW_EVENT_MASK, &events);
    while (!word(target, "XdndAware", XCB_ATOM_ATOM)) free(next(XCB_PROPERTY_NOTIFY));
    proxy = word(target, "XdndProxy", XCB_ATOM_WINDOW);
    assert(proxy && word(proxy, "XdndProxy", XCB_ATOM_WINDOW) == proxy && word(proxy, "XdndAware", XCB_ATOM_ATOM) == 5);
    source = xcb_generate_id(c);
    xcb_window_t root = xcb_setup_roots_iterator(xcb_get_setup(c)).data->root;
    xcb_create_window(c, 0, source, root, 0, 0, 1, 1, 0, XCB_WINDOW_CLASS_INPUT_ONLY, XCB_COPY_FROM_PARENT, 0, NULL);
    uri = atom("text/uri-list");
    selection = atom("XdndSelection");
    copy = atom("XdndActionCopy");
    xcb_set_selection_owner(c, source, selection, XCB_CURRENT_TIME);
    const xcb_atom_t types[] = {XCB_ATOM_STRING, atom("text/plain"), atom("UTF8_STRING"), uri};
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, source, atom("XdndTypeList"), XCB_ATOM_ATOM, 32, 4, types);
    offer(uri, 0, 1);
    send("XdndLeave", 0, 0);
    offer(XCB_ATOM_STRING, 0, 0);
    send("XdndLeave", 0, 0);
    const char remote[] = "file://remote/tmp/file.dat\r\n";
    const char embedded[] = "file:///tmp/good.dat\0file:///tmp/hidden.dat";
    const char escaped[] = "file:///tmp/embedded%00name.dat";
    const char malformed[] = "file:///tmp/bad%FFname.dat";
    const char mixed[] = "file:///tmp/good.dat\r\nhttps://invalid.example/bad.dat\r\n";
    const char huge[100000] = {0};
    drop(remote, sizeof(remote) - 1, 0);
    drop(embedded, sizeof(embedded) - 1, 0);
    drop(escaped, sizeof(escaped) - 1, 0);
    drop(malformed, sizeof(malformed) - 1, 0);
    drop(mixed, sizeof(mixed) - 1, 0);
    drop(huge, sizeof(huge), 0);
    const char files[] = "# two local URLs\r\nfile:///tmp/%E6%B5%8B%E9%87%8F%20%231.ini\r\n"
                         "file://localhost/tmp/%E6%B5%8B%E9%87%8F%20%231.LS4\r\n";
    drop(files, sizeof(files) - 1, 1);
    // Detaching must remove both properties before the window is destroyed.
    // Wait for the actual events so even an immediate close cannot mask leaks.
    unsigned removed = 0;
    xcb_atom_t aware = atom("XdndAware"), association = atom("XdndProxy");
    for (;;) {
        xcb_generic_event_t *ev = xcb_wait_for_event(c);
        assert(ev && ev->response_type);
        uint8_t kind = ev->response_type & 127;
        if (kind == XCB_PROPERTY_NOTIFY) {
            xcb_property_notify_event_t *p = (xcb_property_notify_event_t *)ev;
            if (p->window == target && p->state == XCB_PROPERTY_DELETE) {
                if (p->atom == aware) removed |= 1;
                if (p->atom == association) removed |= 2;
            }
        }
        free(ev);
        if (kind == XCB_DESTROY_NOTIFY) break;
    }
    if (removed != 3) fprintf(stderr, "Drop property removal mask %u (expected 3)\n", removed);
    assert(removed == 3);
    xcb_disconnect(c);
    return 0;
}
