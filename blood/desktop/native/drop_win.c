// Host the drop target on the same STA as Blood's main Win32 window. No
// subclass, shell hooks or second message pump. Only accept copied paths.
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shellapi.h>
#include <stdint.h>
#include <string.h>

extern void *blood_win_hwnd_for_host(uint64_t host);
extern void blood_win_wake_ui(void);
extern uint32_t blood_win_system_appearance(uint32_t *words, uint32_t cap);

// Bit zero is AppsUseLightTheme, independent of the shell and taskbar.
uint32_t gnsscope_system_theme(void) {
    uint32_t flags = 0;
    if (blood_win_system_appearance(&flags, 1) != 1) return 0;
    return (flags & 1u) ? 1 : 2;
}

typedef struct {
    IDropTarget object;
    LONG refs;
    HWND window;
    BOOL enabled, over;
    uint8_t data[3 * 8193];
    size_t count;
} Drop;

static FORMATETC files = {CF_HDROP, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};

static ULONG STDMETHODCALLTYPE add_ref(IDropTarget *object) {
    return (ULONG)InterlockedIncrement(&((Drop *)object)->refs);
}

static ULONG STDMETHODCALLTYPE release(IDropTarget *object) {
    Drop *d = (Drop *)object;
    LONG refs = InterlockedDecrement(&d->refs);
    if (refs == 0) HeapFree(GetProcessHeap(), 0, d);
    return (ULONG)refs;
}

static HRESULT STDMETHODCALLTYPE query(IDropTarget *object, REFIID iid, void **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IDropTarget)) return E_NOINTERFACE;
    *out = object;
    add_ref(object);
    return S_OK;
}

static void hover(Drop *d, BOOL over) {
    if (d->over != over) { d->over = over; blood_win_wake_ui(); }
}

static BOOL accepting(Drop *d) {
    return d->enabled && !d->count && d->window && IsWindowEnabled(d->window);
}

static HRESULT STDMETHODCALLTYPE enter(IDropTarget *object, IDataObject *source, DWORD keys, POINTL pt, DWORD *effect) {
    (void)keys; (void)pt;
    Drop *d = (Drop *)object;
    if (!effect) return E_POINTER;
    hover(d, accepting(d) && (*effect & DROPEFFECT_COPY) && source && IDataObject_QueryGetData(source, &files) == S_OK);
    *effect = d->over ? DROPEFFECT_COPY : DROPEFFECT_NONE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE over(IDropTarget *object, DWORD keys, POINTL pt, DWORD *effect) {
    (void)keys; (void)pt;
    Drop *d = (Drop *)object;
    if (!effect) return E_POINTER;
    *effect = d->over && accepting(d) ? (*effect & DROPEFFECT_COPY) : DROPEFFECT_NONE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE leave(IDropTarget *object) {
    hover((Drop *)object, FALSE);
    return S_OK;
}

static size_t paths(HDROP handle, uint8_t *data, size_t size) {
    UINT total = DragQueryFileW(handle, 0xffffffffu, NULL, 0);
    size_t used = 0;
    for (UINT i = 0; i < total && i < 3; ++i) {
        WCHAR path[8193];
        UINT len = DragQueryFileW(handle, i, NULL, 0);
        if (!len || len >= 8193 || DragQueryFileW(handle, i, path, 8193) != len) return 0;
        BOOL drive = len >= 3 && ((path[0] >= L'A' && path[0] <= L'Z') || (path[0] >= L'a' && path[0] <= L'z'))
            && path[1] == L':' && (path[2] == L'\\' || path[2] == L'/');
        if (!drive && !(len > 2 && path[0] == L'\\' && path[1] == L'\\')) return 0;
        int n = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, path, (int)len + 1,
                                    (char *)data + used, (int)(size - used), NULL, NULL);
        if (n <= 1 || n > 8193) return 0;
        used += (size_t)n;
    }
    return used;
}

static HRESULT STDMETHODCALLTYPE drop_files(IDropTarget *object, IDataObject *source, DWORD keys, POINTL pt, DWORD *effect) {
    (void)keys; (void)pt;
    if (!effect) return E_POINTER;
    Drop *d = (Drop *)object;
    BOOL take = d->over && accepting(d) && (*effect & DROPEFFECT_COPY);
    *effect = DROPEFFECT_NONE;
    hover(d, FALSE);
    STGMEDIUM medium = {0};
    if (take && source && IDataObject_GetData(source, &files, &medium) == S_OK) {
        if (medium.tymed == TYMED_HGLOBAL && medium.hGlobal && accepting(d)) {
            d->count = paths((HDROP)medium.hGlobal, d->data, sizeof(d->data));
            if (d->count) *effect = DROPEFFECT_COPY;
            blood_win_wake_ui();
        }
        ReleaseStgMedium(&medium);
    }
    return S_OK;
}

static IDropTargetVtbl vtable = {query, add_ref, release, enter, over, leave, drop_files};
static Drop *target;

static void detach(void) {
    if (!target) return;
    Drop *d = target;
    target = NULL;
    d->enabled = FALSE;
    if (IsWindow(d->window)) (void)RevokeDragDrop(d->window);
    d->window = NULL;
    release(&d->object);
    OleUninitialize();
}

void gnsscope_win_attach(uint64_t host) {
    HWND wnd = (HWND)blood_win_hwnd_for_host(host);
    if (target && target->window == wnd) return;
    detach();
    if (!wnd || GetWindowThreadProcessId(wnd, NULL) != GetCurrentThreadId() || FAILED(OleInitialize(NULL))) return;
    Drop *d = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(*d));
    if (!d) { OleUninitialize(); return; }
    d->refs = 1;
    d->object.lpVtbl = &vtable;
    d->window = wnd;
    if (FAILED(RegisterDragDrop(wnd, &d->object))) { release(&d->object); OleUninitialize(); return; }
    target = d;
}

uint64_t gnsscope_drop_poll(uint64_t mode, uint8_t *out, size_t capacity) {
    if (mode == 2) { detach(); return 0; }
    Drop *d = target;
    if (!d) return 0;
    d->enabled = (mode & 1) != 0;
    if (!d->enabled) { d->over = FALSE; d->count = 0; return 0; }
    if (!d->count) return d->over ? 1 : 0;
    size_t n = d->count;
    d->count = 0;
    if (n > capacity) return 2;
    memcpy(out, d->data, n);
    return 2 + n;
}
