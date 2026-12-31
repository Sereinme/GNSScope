// GTK 3 is optional. Keep headless reception and native rendering independent
// of the toolkit. Only initialize it on a user request on the window thread.
#include <ctype.h>
#include <dlfcn.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

// Read the user's application preference without spawning a process, opening
// a display or starting a GTK event loop. Some desktops omit this schema.
uint32_t gnsscope_system_theme(void) {
    const char *override = getenv("GTK_THEME");
    if (override && *override) {
        for (const char *p = override; *p; ++p) {
            if (!strncasecmp(p, "dark", 4)) return 2;
        }
        return 1;
    }
    static int tried;
    static void *prefs;
    static char *(*read_string)(void *, const char *);
    static void (*release_string)(void *);
    if (!tried) {
        tried = 1;
        void *lib = dlopen("libgio-2.0.so.0", RTLD_NOW | RTLD_LOCAL);
        if (!lib) return 0;
        void *(*source)(void) = dlsym(lib, "g_settings_schema_source_get_default");
        void *(*lookup)(void *, const char *, int) = dlsym(lib, "g_settings_schema_source_lookup");
        int (*has_key)(void *, const char *) = dlsym(lib, "g_settings_schema_has_key");
        void *(*create)(void *, void *, const char *) = dlsym(lib, "g_settings_new_full");
        void (*unref)(void *) = dlsym(lib, "g_settings_schema_unref");
        read_string = dlsym(lib, "g_settings_get_string");
        release_string = dlsym(lib, "g_free");
        if (!source || !lookup || !has_key || !create || !unref || !read_string || !release_string) return 0;
        void *root = source();
        void *schema = root ? lookup(root, "org.gnome.desktop.interface", 1) : NULL;
        if (!schema) return 0;
        if (has_key(schema, "color-scheme")) prefs = create(schema, NULL, NULL);
        unref(schema);
    }
    if (!prefs) return 0;
    char *scheme = read_string(prefs, "color-scheme");
    if (!scheme) return 0;
    uint32_t result = !strcmp(scheme, "prefer-dark") ? 2 : 1;
    release_string(scheme);
    return result;
}

typedef struct Node { void *data; struct Node *next; } Node;

typedef struct {
    void (*gtk_disable_setlocale)(void);
    int (*gtk_init_check)(int *, char ***);
    void *(*gtk_file_chooser_native_new)(const char *, void *, int, const char *, const char *);
    void (*gtk_file_chooser_set_select_multiple)(void *, int);
    void (*gtk_file_chooser_set_current_name)(void *, const char *);
    void (*gtk_file_chooser_set_local_only)(void *, int);
    void *(*gtk_file_filter_new)(void);
    void (*gtk_file_filter_add_pattern)(void *, const char *);
    void (*gtk_file_chooser_add_filter)(void *, void *);
    int (*gtk_native_dialog_run)(void *);
    void (*gtk_native_dialog_destroy)(void *);
    Node *(*gtk_file_chooser_get_filenames)(void *);
    void *(*gdk_atom_intern_static_string)(const char *);
    void *(*gtk_clipboard_get)(void *);
    char **(*gtk_clipboard_wait_for_uris)(void *);
    char *(*g_filename_from_uri)(const char *, char **, void **);
    char **(*g_uri_list_extract_uris)(const char *);
    int (*g_utf8_validate)(const char *, ptrdiff_t, const char **);
    void (*g_strfreev)(char **);
    void (*g_slist_free_full)(Node *, void (*)(void *));
    void (*g_object_unref)(void *);
    void (*g_free)(void *);
} Gtk;

static Gtk api;

#define LOAD(sym) if (!(api.sym = dlsym(lib, #sym))) return 0

static int load_glib(void) {
    static int tried, ready;
    if (tried) return ready;
    tried = 1;
    void *lib = dlopen("libglib-2.0.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
    LOAD(g_filename_from_uri);
    LOAD(g_uri_list_extract_uris);
    LOAD(g_utf8_validate);
    LOAD(g_strfreev);
    LOAD(g_free);
    return ready = 1;
}

static int load_gtk(void) {
    static int tried, ready;
    if (tried) return ready;
    tried = 1;
    if (!load_glib()) return 0;
    void *lib = dlopen("libgtk-3.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
    LOAD(gtk_disable_setlocale);
    LOAD(gtk_init_check);
    LOAD(gtk_file_chooser_native_new);
    LOAD(gtk_file_chooser_set_select_multiple);
    LOAD(gtk_file_chooser_set_current_name);
    LOAD(gtk_file_chooser_set_local_only);
    LOAD(gtk_file_filter_new);
    LOAD(gtk_file_filter_add_pattern);
    LOAD(gtk_file_chooser_add_filter);
    LOAD(gtk_native_dialog_run);
    LOAD(gtk_native_dialog_destroy);
    LOAD(gtk_file_chooser_get_filenames);
    LOAD(gdk_atom_intern_static_string);
    LOAD(gtk_clipboard_get);
    LOAD(gtk_clipboard_wait_for_uris);
    LOAD(g_slist_free_full);
    LOAD(g_object_unref);
#undef LOAD
    api.gtk_disable_setlocale();
    ready = api.gtk_init_check(NULL, NULL);
    return ready;
}

static int append_path(const char *s, uint8_t *out, size_t *used, size_t cap) {
    if (!s || s[0] != '/' || !api.g_utf8_validate(s, -1, NULL)) return 0;
    size_t len = strlen(s) + 1;
    if (len > 8193 || len > cap - *used) return 0;
    memcpy(out + *used, s, len);
    *used += len;
    return 1;
}

static size_t uri_paths(char **uris, uint8_t *out, size_t cap) {
    if (!uris) return 0;
    size_t used = 0;
    for (unsigned j = 0; j < 3 && uris[j]; ++j) {
        char *host = NULL;
        char *path = api.g_filename_from_uri(uris[j], &host, NULL);
        int ok = (!host || !*host || !strcasecmp(host, "localhost")) && append_path(path, out, &used, cap);
        api.g_free(host);
        api.g_free(path);
        if (!ok) { used = SIZE_MAX; break; }
    }
    api.g_strfreev(uris);
    return used;
}

// Clipboard and Xdnd use the same URI rules. No GTK initialization on a drop.
size_t gnsscope_linux_uris(const char *text, uint8_t *out, size_t cap) {
    if (!load_glib()) return 0;
    size_t n = uri_paths(api.g_uri_list_extract_uris(text), out, cap);
    return n == SIZE_MAX ? 0 : n;
}

static uint64_t clipboard(uint8_t *out, size_t cap) {
    void *board = api.gtk_clipboard_get(api.gdk_atom_intern_static_string("CLIPBOARD"));
    if (!board) return UINT64_MAX;
    return uri_paths(api.gtk_clipboard_wait_for_uris(board), out, cap);
}

// 0 clipboard, 1 open, 2 open multiple, 3 save. A selected file and
// its INI are one recording. Three paths signal a larger selection.
uint64_t gnsscope_linux_files(uint32_t action, const uint8_t *title, size_t nt,
                             const uint8_t *name, size_t nn, const uint8_t *ext, size_t ne,
                             uint8_t *out, size_t cap) {
    if (action > 3 || nt > 1024 || nn > 1024 || ne > 32 || !out || !load_gtk()) return UINT64_MAX;
    if (!action) return clipboard(out, cap);
    char caption[1025] = {0}, suggested[1025] = {0}, pattern[4 * 32 + 3] = "*.";
    if (nt) memcpy(caption, title, nt);
    if (nn) memcpy(suggested, name, nn);
    for (size_t i = 0; i < ne; ++i) {
        if (!isalnum(ext[i])) return UINT64_MAX;
        pattern[2 + 4*i] = '[';
        pattern[3 + 4*i] = (char)tolower(ext[i]);
        pattern[4 + 4*i] = (char)toupper(ext[i]);
        pattern[5 + 4*i] = ']';
    }
    void *dialog = api.gtk_file_chooser_native_new(caption, NULL, action == 3, NULL, NULL);
    if (!dialog) return UINT64_MAX;
    api.gtk_file_chooser_set_local_only(dialog, 1);
    if (action == 2) api.gtk_file_chooser_set_select_multiple(dialog, 1);
    if (action == 3 && nn) api.gtk_file_chooser_set_current_name(dialog, suggested);
    if (ne) {
        void *filter = api.gtk_file_filter_new();
        api.gtk_file_filter_add_pattern(filter, pattern);
        api.gtk_file_chooser_add_filter(dialog, filter);
    }
    size_t used = 0;
    if (api.gtk_native_dialog_run(dialog) == -3 /* GTK_RESPONSE_ACCEPT */) {
        Node *files = api.gtk_file_chooser_get_filenames(dialog);
        unsigned count = 0;
        for (Node *f = files; f && count < 3; f = f->next, ++count) {
            if (!append_path(f->data, out, &used, cap)) { used = SIZE_MAX; break; }
        }
        api.g_slist_free_full(files, api.g_free);
        if (!used) used = SIZE_MAX;
    }
    api.gtk_native_dialog_destroy(dialog);
    api.g_object_unref(dialog);
    return used;
}
