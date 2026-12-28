"""Test the exact QA change in a disposable hosted runner, including the 35s failure path."""
import ctypes as c
from ctypes import wintypes as w
import importlib
import json
import os
from pathlib import Path
import sys
import time

assert os.environ.get('GITHUB_ACTIONS') == 'true' and os.environ.get('GNSSCOPE_TEST_HOST') == 'github-hosted'
sys.path.insert(0, str(Path('verification/scripts').resolve()))
frame = importlib.import_module('check-windows-frame')
assert Path(frame.__file__).resolve().parent == Path('verification/scripts').resolve()
binary, root = map(Path, sys.argv[1:3])
release = 'captured' if sys.argv[3] == 'installed' else 'nonclient'
user = c.windll.user32
frame.gdi = c.windll.gdi32


class CancelRestore:
    count = 0

    def __getattr__(self, name):
        return getattr(user, name)

    def PostMessageW(self, hwnd, event, param, coords):
        result = user.PostMessageW(hwnd, event, param, coords)
        if event == frame.WM_NCLBUTTONDOWN and param == frame.HTMAXBUTTON and user.IsZoomed(hwnd):
            self.count += 1
            assert result and user.PostMessageW(hwnd, 0x200, 0, frame.coordinates(955, 22))
        return result


negative = root / 'negative'
negative.mkdir()
frame.user = proxy = CancelRestore()
try:
    frame.live_windows(binary, negative, dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(negative/'negative.sqlite3')), release)
except RuntimeError as exc:
    assert str(exc) == 'Failed to restore settings, exit status None', str(exc)
else:
    raise AssertionError('Cancelled click passed')
finally:
    frame.user = user
events = [json.loads(x) for x in (negative/f'actions-{release}.jsonl').read_text().splitlines()]
restore = [r for r in events if r['operation'] == 'settings restore']
assert proxy.count == 1 and [r['event'] for r in restore].count('queued') == 1
assert restore[-1]['event'] == 'failed' and restore[-1]['elapsed_ms'] >= 35000
assert all(r['maximized'] for r in restore if r['event'] == 'state')
print('Expected stuck restore rejected after', restore[-1]['elapsed_ms'], flush=True)


class MouseInput(c.Structure):
    _fields_ = [('x', w.LONG), ('y', w.LONG), ('data', w.DWORD), ('flags', w.DWORD),
                ('time', w.DWORD), ('extra', c.c_size_t)]


class Input(c.Structure):
    _fields_ = [('type', w.DWORD), ('mouse', MouseInput)]


class NoDesktop(Exception):
    pass


user.WindowFromPoint.restype = w.HWND
user.WindowFromPoint.argtypes = [w.POINT]
user.GetForegroundWindow.restype = w.HWND
user.GetCursorPos.argtypes = [c.POINTER(w.POINT)]
user.SendInput.argtypes = [w.UINT, c.POINTER(Input), c.c_int]
user.SendInput.restype = w.UINT


def pointer(hwnd, hit, kind, trace):
    state = frame.geometry(hwnd)
    sw, sh = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
    if not state['maximized'] and state['client'][0] + state['client'][2] > sw:
        assert user.SetWindowPos(hwnd, None, 16, 16, sw-48, sh-96, 0x14)
        time.sleep(.4)
        state = frame.geometry(hwnd)
        trace('fit-on-runner-screen', **state)
    scale = state['dpi'] / 96
    x = state['client'][2] - int({8: 2.5, 9: 1.5, 20: .5}[hit] * int(46*scale+.5))
    y = round(22 * scale)
    p = w.POINT(x, y)
    assert user.ClientToScreen(hwnd, c.byref(p))
    assert frame.message(hwnd, frame.WM_NCHITTEST, 0, frame.coordinates(p.x, p.y)) == hit
    if user.WindowFromPoint(p) != hwnd.value or user.GetForegroundWindow() != hwnd.value:
        raise NoDesktop('GNSScope is not foreground at the target')
    current = w.POINT()
    if not user.SetCursorPos(p.x, p.y) or not user.GetCursorPos(c.byref(current)):
        raise NoDesktop('No cursor on the runner input desktop')
    if (current.x, current.y) != (p.x, p.y) or user.WindowFromPoint(current) != hwnd.value or user.GetForegroundWindow() != hwnd.value:
        raise NoDesktop('Target unavailable on the input desktop')
    pair = (Input * 2)(Input(0, MouseInput(flags=2)), Input(0, MouseInput(flags=4)))
    n = user.SendInput(2, pair, c.sizeof(Input))
    trace('send-input', count=n, screen=[p.x, p.y], hit=hit, **state)
    if n == 0:
        raise NoDesktop('Runner did not accept SendInput')
    assert n == 2


native = root / 'input'
native.mkdir()
frame.caption = pointer
try:
    frame.live_windows(binary, native, dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(native/'input.sqlite3')), 'nonclient')
except NoDesktop as exc:
    print('Hosted desktop limitation:', exc, flush=True)
