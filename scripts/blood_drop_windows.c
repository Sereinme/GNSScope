// Standalone OLE check. No explorer session, real files or clipboard needed.
#include "../blood/desktop/native/drop_win.c"
#include <assert.h>
#include <shlobj.h>
#include <stdio.h>

static HWND window;
static unsigned wakes;
void *blood_win_hwnd_for_host(uint64_t host) { return host == 1 ? window : NULL; }
void blood_win_wake_ui(void) { ++wakes; }
static uint32_t appearance;
uint32_t blood_win_system_appearance(uint32_t *flags, uint32_t cap) {
    assert(flags && cap == 1);
    if (appearance == UINT32_MAX) return 0;
    *flags = appearance;
    return 1;
}

static IDataObject *offer(const wchar_t *paths_w, size_t bytes) {
    IDataObject *data = NULL;
    assert(SHCreateDataObject(NULL, 0, NULL, NULL, &IID_IDataObject, (void **)&data) == S_OK);
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, sizeof(DROPFILES) + bytes);
    assert(block);
    DROPFILES *p = GlobalLock(block);
    assert(p);
    p->pFiles = sizeof(*p);
    p->fWide = TRUE;
    memcpy(p + 1, paths_w, bytes);
    GlobalUnlock(block);
    STGMEDIUM medium = {0};
    medium.tymed = TYMED_HGLOBAL;
    medium.hGlobal = block;
    assert(IDataObject_SetData(data, &files, &medium, TRUE) == S_OK);
    return data;
}

int main(void) {
    appearance = 2; assert(gnsscope_system_theme() == 2);
    appearance = 1; assert(gnsscope_system_theme() == 1);
    appearance = UINT32_MAX; assert(gnsscope_system_theme() == 0);
    window = CreateWindowExW(0, L"STATIC", L"GNSScope test", WS_OVERLAPPEDWINDOW,
                             0, 0, 320, 240, NULL, NULL, GetModuleHandleW(NULL), NULL);
    assert(window);
    gnsscope_win_attach(1);
    assert(target && target->window == window);
    IDropTarget *obj = &target->object;
    uint8_t out[24579] = {0};
    const wchar_t names[] = L"D:\\录制\\星 #1.ini\0D:\\录制\\星 #1.LS4\0";
    const char expected[] = "D:\\录制\\星 #1.ini\0D:\\录制\\星 #1.LS4";
    IDataObject *data = offer(names, sizeof(names));
    POINTL pt = {0};
    DWORD effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragEnter(obj, data, 0, pt, &effect) == S_OK && effect == 0);
    assert(gnsscope_drop_poll(1, out, sizeof(out)) == 0);
    effect = DROPEFFECT_MOVE;
    assert(IDropTarget_DragEnter(obj, data, 0, pt, &effect) == S_OK && effect == 0);
    for (int n = 0; n < 3; ++n) {
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        assert(IDropTarget_DragEnter(obj, data, 0, pt, &effect) == S_OK && effect == DROPEFFECT_COPY);
        assert(gnsscope_drop_poll(1, out, sizeof(out)) == 1);
        if (!n) {
            assert(IDropTarget_DragLeave(obj) == S_OK);
        } else {
            assert(IDropTarget_Drop(obj, data, 0, pt, &effect) == S_OK && effect == DROPEFFECT_COPY);
            if (n == 1) assert(gnsscope_drop_poll(1, out, 1) == 2);
            else {
                assert(gnsscope_drop_poll(1, out, sizeof(out)) == 2 + sizeof(expected));
                assert(!memcmp(out, expected, sizeof(expected)));
            }
        }
        assert(gnsscope_drop_poll(1, out, sizeof(out)) == 0);
    }
    assert(wakes >= 6);
    IDataObject_Release(data);
    const wchar_t relative[] = L"bad.dat\0";
    data = offer(relative, sizeof(relative));
    effect = DROPEFFECT_COPY;
    assert(IDropTarget_DragEnter(obj, data, 0, pt, &effect) == S_OK);
    assert(IDropTarget_Drop(obj, data, 0, pt, &effect) == S_OK && effect == DROPEFFECT_NONE);
    assert(gnsscope_drop_poll(1, out, sizeof(out)) == 0);
    IDataObject_Release(data);
    assert(!gnsscope_drop_poll(2, out, sizeof(out)) && !target);
    assert(DestroyWindow(window));
    puts("Win32 OLE registration, hover, cancellation, paired paths and rejection OK");
    return 0;
}
