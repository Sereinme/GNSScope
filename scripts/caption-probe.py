"""Isolated #363 experiment. Never used for a package acceptance decision."""
import ctypes as c
from ctypes import wintypes as w
import importlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

frame = importlib.import_module('check-windows-frame')
user = frame.user = c.windll.user32
frame.gdi = c.windll.gdi32
binary, output = map(Path, sys.argv[1:])
assert frame.digest(binary) == 'a5bbb49e84c66ed111060a3c30b0d4c200d275d12a1676679ba9a87978a8dc78'
user.SetThreadDpiAwarenessContext(c.c_void_p(-4))


class GuiInfo(c.Structure):
    _fields_ = [('size', w.DWORD), ('flags', w.DWORD), ('active', w.HWND), ('focus', w.HWND),
                ('capture', w.HWND), ('menu', w.HWND), ('move', w.HWND), ('caret', w.HWND), ('rect', w.RECT)]


def capture(hwnd):
    tid = user.GetWindowThreadProcessId(hwnd, None)
    info = GuiInfo()
    info.size = c.sizeof(info)
    assert tid and user.GetGUIThreadInfo(tid, c.byref(info))
    return (info.capture == hwnd.value, info.active == hwnd.value, info.flags)


def find_window(process, name):
    found = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def examine(handle, _):
        hwnd = w.HWND(handle)
        pid = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
        if pid.value == process.pid and user.IsWindowVisible(hwnd):
            title = c.create_unicode_buffer(256)
            user.GetWindowTextW(hwnd, title, len(title))
            if title.value.startswith(name):
                found.append(hwnd)
        return True

    end = time.monotonic() + 35
    while not found:
        assert process.poll() is None and time.monotonic() < end, name
        user.EnumWindows(examine, 0)
        if not found:
            time.sleep(.1)
    hwnd, = found
    assert frame.message(hwnd, frame.WM_GETICON, 0)
    assert frame.message(hwnd, frame.WM_GETICON, 1)
    width, scale = frame.client(hwnd)
    assert frame.message(hwnd, frame.WM_NCHITTEST, 0, frame.position(hwnd, width // 2, round(22*scale))) == frame.HTCAPTION
    return hwnd


def observe(hwnd, mode, kind):
    before = frame.geometry(hwnd)
    scale = before['dpi'] / 96
    x = before['client'][2] - int(1.5 * int(46 * scale + .5))
    y = round(22 * scale)
    point = frame.position(hwnd, x, y)
    client = frame.coordinates(x, y)
    button = frame.HTMAXBUTTON
    hit = frame.message(hwnd, frame.WM_NCHITTEST, 0, point)
    assert hit == button
    up = (frame.WM_NCLBUTTONUP, button, point) if kind == 'nonclient' else (frame.WM_LBUTTONUP, 0, client)
    first = last = None
    start = time.perf_counter_ns()
    if mode == 'posted':
        assert user.PostMessageW(hwnd, frame.WM_NCLBUTTONDOWN, button, point)
        assert user.PostMessageW(hwnd, *up)
    else:
        frame.message(hwnd, frame.WM_NCLBUTTONDOWN, button, point)
        if mode != 'original':
            first = capture(hwnd)
            if mode in ('move-up', 'move-held'):
                frame.message(hwnd, 0x200, 0 if mode == 'move-up' else frame.MK_LBUTTON, client)
            if mode == 'gap':
                time.sleep(.050)
            last = capture(hwnd)
        frame.message(hwnd, *up)
    send_us = (time.perf_counter_ns() - start) // 1000
    # Snapshot each independent trial, including cancelled clicks. The actual
    # package gate in check-windows-frame.py separately requires the full transition.
    time.sleep(.35)
    after = frame.geometry(hwnd)
    assert after['visible'] and not after['minimized']
    return dict(mode=mode, release=kind, hit=hit, before=before, after=after, first=first, last=last,
                end=capture(hwnd), changed=before['maximized'] != after['maximized'], send_us=send_us)


for kind in ('nonclient', 'captured'):
    q = output / kind
    q.mkdir(parents=True)
    with (q/'observations.jsonl').open('x') as f, (q/'app.log').open('xb') as log:
        proc = subprocess.Popen([binary], cwd=q, env=dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(q/'library.sqlite3'), GNSSCOPE_SPLASH='0'),
                                stdout=log, stderr=subprocess.STDOUT)
        try:
            workbench = find_window(proc, 'GNSScope')
            frame.open_settings(workbench)
            settings = find_window(proc, 'Settings')
            for step in range(24):
                for mode in (('original', 'posted', 'sample', 'gap', 'move-up', 'move-held') if step < 6 else ('original', 'posted', 'sample')):
                    row = observe(settings, mode, kind)
                    print(json.dumps(row), file=f, flush=True)
                    print(kind, mode, row['before']['maximized'], row['changed'], row['first'], row['last'], row['send_us'], flush=True)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
