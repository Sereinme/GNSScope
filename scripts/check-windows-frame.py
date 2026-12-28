"""Check the packaged Windows title bars, embedded artwork and live HWNDs in an isolated library."""

import argparse
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import time

from qa_common import ROOT, digest, fresh_directory, require, save


ICON = ROOT / 'packaging/windows/GNSScope.ico'
WM_GETICON, WM_NCHITTEST = 0x7F, 0x84
WM_NCLBUTTONDOWN, WM_NCLBUTTONUP = 0xA1, 0xA2
WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON = 0x201, 0x202, 1
HTCLIENT, HTCAPTION, HTMINBUTTON, HTMAXBUTTON, HTTOP, HTCLOSE = 1, 2, 8, 9, 12, 20
SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT = 0x02, 0x20
WINDOW_TIMEOUT_SECONDS = 35


def artwork(binary):
    exe, ico = binary.read_bytes(), ICON.read_bytes()
    require(struct.unpack_from('<HHH', ico) == (0, 1, 7), 'Unexpected GNSScope.ico directory')
    sizes = []
    for i in range(7):
        width, height, length, offset = struct.unpack_from('<BB6xII', ico, 6 + 16 * i)
        image = ico[offset:offset + length]
        require(width == height and len(image) == length > 0 and image in exe, f'Missing icon {i}')
        sizes.append(width or 256)
    require(sorted(sizes) == [16, 24, 32, 48, 64, 128, 256], f'Wrong icon sizes {sizes}')
    return sorted(sizes)


def layouts(binary, output, env):
    frames = {}

    def render(name, size, scale, *taps, settings=False, chinese=False, light=False, splash=False):
        width, height = size
        script, tree, png = (output / f'{name}.{ext}' for ext in ('input.json', 'tree.json', 'png'))
        save(script, [dict(t=.25 + .75 * i, type='tap', key=key) for i, key in enumerate(taps)])
        args = [binary, '--size', f'{width}x{height}', '--scale', str(scale), '--fps', '4',
                '--script', script, '--at', str(.5 if splash else 1 + .75 * len(taps)),
                '--tree', tree, '--snap', png]
        if settings:
            args.extend(['--window', 'settings'])
        if not splash:
            args.append('--settle')
        subprocess.run(args, env=dict(env, GNSSCOPE_SPLASH=str(int(splash))), cwd=output,
                       timeout=120, check=True)
        data = json.loads(tree.read_bytes())
        require(not data['warnings'] and data['viewport'] == list(size) and data['scale'] == scale,
                f"{name}: bad viewport or layout warnings {data['warnings']}")
        keys = {e['key']: e for e in data['elements'] if e.get('key')}
        root, bar = ('settings-window', 'settings-titlebar') if settings else ('workbench', 'workbench-titlebar')
        require(keys['rune-frame']['rect'] == keys[root]['rect'] == [0, 0, width, height]
                and keys[bar]['rect'] == [0, 0, width, 44], f'{name}: expected one integrated bar')
        require(keys[root]['fill'] == ('#f2f2f4ff' if light else '#111214ff'), f'{name}: wrong theme')
        labels = ('最小化', '最大化', '关闭') if chinese else ('Minimize', 'Maximize', 'Close')
        cell = int(46 * scale + .5) / scale
        edge = width - 3 * cell
        for i, action in enumerate(('minimize', 'maximize', 'close')):
            b = keys['rune-caption-' + action]
            expected = [edge + cell * i, 0, cell, 44]
            require(b['role'] == 'button' and not b['inert'] and b['label'] == labels[i]
                    and all(abs(x - y) < .1 for x, y in zip(b['rect'], expected)), f'{name}: {b}')
        if settings:
            require(keys['settings-title']['rect'][1] >= 44, f'{name}: settings overlap caption')
        else:
            for key in ('workbench-logo', 'workbench-name', 'signal-heading', 'open-settings', 'commands',
                        'nav-runs', 'nav-config', 'experiments-toggle'):
                x, y, bw, bh = keys[key]['rect']
                require(0 < bw <= edge - x and 0 <= y < y + bh <= 44, f'{name}: {key} outside title bar')
            require(not keys['workbench-name'].get('textCut'), f'{name}: clipped wordmark')
            gx, gy = gear_point(int(width * scale + .5), scale)
            x, y, bw, bh = keys['open-settings']['rect']
            require(x < gx / scale < x + bw and y < gy / scale < y + bh, f'{name}: miss on settings button')
        require(png.stat().st_size > 4096, f'{name}: missing render')
        frames[name] = dict(size=size, scale=scale, labels=labels, caption=keys['rune-caption']['rect'],
                            light=light, sha256=digest(png))
        print(f'{name} {width}x{height} at {scale}x, caption {frames[name]["caption"]}', flush=True)
        return keys

    small = (540, 520)
    launch = render('launch', small, 1.25, splash=True)
    require(launch['skip-launch']['rect'][1] >= 44, 'Splash intercepts the title bar')
    render('workbench', (1568, 900), 1)
    focus = render('focus', small, 1.25, 'next-epoch', 'commands', 'command-focus')
    require({'focus-layout', 'navigation-back', 'navigation-forward'} <= focus.keys(), 'Missing replay tools')
    menu = render('menu', (598, 520), 1, 'commands')
    require(menu['command-palette']['rect'][1] >= 44 and menu['commands']['inert'], 'Menu over caption')
    render('settings', (490, 400), 2, 'pref-launch', settings=True)
    render('language', (744, 488), 1.5, 'language-zh', settings=True, chinese=True)
    render('appearance', (490, 400), 1.25, 'settings-appearance', 'scheme-light',
           settings=True, chinese=True, light=True)
    render('about', (744, 488), 1, 'settings-about', settings=True, chinese=True, light=True)
    runs = render('runs', small, 2, 'nav-runs', chinese=True, light=True)
    require('runs-dock' in runs and 'nav-analysis' in runs, 'Missing compact sidebar controls')
    render('tracking', (1568, 900), 1.5, 'view-tracking', chinese=True, light=True)
    return frames


class IconInfo(c.Structure):
    _fields_ = [('icon', w.BOOL), ('x', w.DWORD), ('y', w.DWORD), ('mask', w.HBITMAP), ('color', w.HBITMAP)]


def pixels(handle, size):
    """Compare rendered BGRA bytes, since even an unrelated default icon can have a valid handle."""
    info = IconInfo()
    require(handle and user.GetIconInfo(w.HICON(handle), c.byref(info)), 'Missing window icon')
    try:
        buf = c.create_string_buffer(size * size * 4 + 4)
        count = gdi.GetBitmapBits(w.HBITMAP(info.color), len(buf), buf)
        require(count == size * size * 4 and any(buf.raw[:count]), f'Wrong bitmap size for {size}px: {count}')
        return hashlib.sha256(buf.raw[:count]).hexdigest()
    finally:
        gdi.DeleteObject(w.HBITMAP(info.color))
        gdi.DeleteObject(w.HBITMAP(info.mask))


def message(hwnd, msg, param=0, point=0):
    # The first icon query can arrive while a newly visible window is still rendering.
    # SMTO_ABORTIFHUNG would cut off the startup allowance after five seconds.
    if msg == WM_GETICON:
        flags, timeout = SMTO_ERRORONEXIT, WINDOW_TIMEOUT_SECONDS * 1000
    else:
        flags, timeout = SMTO_ABORTIFHUNG, 5000
    result = c.c_size_t()
    require(user.SendMessageTimeoutW(hwnd, msg, w.WPARAM(param), w.LPARAM(point), flags, timeout, c.byref(result)),
            f'Window did not answer {msg:#x} within {timeout} ms')
    return result.value


def geometry(hwnd):
    rect = w.RECT()
    origin = w.POINT()
    require(user.GetClientRect(hwnd, c.byref(rect)), 'Missing client area')
    require(user.ClientToScreen(hwnd, c.byref(origin)), 'Missing client origin')
    dpi = user.GetDpiForWindow(hwnd)
    require(dpi, 'Missing window DPI')
    return dict(client=[origin.x, origin.y, rect.right, rect.bottom], dpi=dpi,
                maximized=bool(user.IsZoomed(hwnd)), minimized=bool(user.IsIconic(hwnd)),
                visible=bool(user.IsWindowVisible(hwnd)))


def client(hwnd):
    state = geometry(hwnd)
    return state['client'][2], state['dpi'] / 96


def coordinates(x, y):
    return (x & 65535) | ((y & 65535) << 16)


def position(hwnd, x, y):
    point = w.POINT(x, y)
    require(user.ClientToScreen(hwnd, c.byref(point)), 'Missing window origin')
    return coordinates(point.x, point.y)


def gear_point(width, scale):
    # 24 pt from the caption is inside the gear in both compact and wide layouts.
    return width - 3 * int(46 * scale + .5) - round(24 * scale), round(22 * scale)


def open_settings(hwnd):
    # Rune 17fec8d starts --window-script on GPU acquisition. Software-only runners can
    # stay on the CPU painter indefinitely. Send the gear its real client coordinates.
    x, y = gear_point(*client(hwnd))
    require(message(hwnd, WM_NCHITTEST, 0, position(hwnd, x, y)) == HTCLIENT, 'Gear drags window')
    for event, buttons in ((WM_LBUTTONDOWN, MK_LBUTTON), (WM_LBUTTONUP, 0)):
        require(user.PostMessageW(hwnd, event, buttons, coordinates(x, y)), 'Could not click Settings')


def accessible_controls(workbench, settings):
    # A headless Rune tree also exists in builds without a UI Automation provider.
    script = Path(__file__).with_name('windows-accessibility.ps1')
    data = subprocess.check_output([
        'powershell.exe', '-NoProfile', '-NonInteractive', '-Mta', '-File', str(script),
        str(workbench.value), str(settings.value),
    ], timeout=WINDOW_TIMEOUT_SECONDS)
    labels = json.loads(data.decode('utf-8-sig'))
    require(labels in (
        {'open-settings': 'Settings…', 'commands': 'Commands',
         'settings-general': 'General', 'settings-appearance': 'Appearance'},
        {'open-settings': '设置…', 'commands': '命令',
         'settings-general': '常规', 'settings-appearance': '外观'},
    ), f'Unexpected UI Automation labels {labels}')
    return labels


def caption(hwnd, hit, release, trace):
    state = geometry(hwnd)
    width, scale = state['client'][2], state['dpi'] / 96
    cell = int(46 * scale + .5)
    x = width - int({HTMINBUTTON: 2.5, HTMAXBUTTON: 1.5, HTCLOSE: .5}[hit] * cell)
    y = round(22 * scale)
    point = position(hwnd, x, y)
    actual = message(hwnd, WM_NCHITTEST, 0, point)
    trace('hit', **state, at=[x, y], expected=hit, actual=actual)
    require(actual == hit, f'Caption expected hit {hit}, got {actual}')
    # A synchronous round trip after SetCapture lets Rune see a cursor move
    # with no physical button held and cancel the synthetic press (#363).
    # Queue one pair, then check the actual window transition independently.
    up = ((WM_LBUTTONUP, 0, coordinates(x, y)) if release == 'captured'
          else (WM_NCLBUTTONUP, hit, point))
    for event, param, at in ((WM_NCLBUTTONDOWN, hit, point), up):
        require(user.PostMessageW(hwnd, event, param, at), f'Could not post caption message {event:#x}')
    trace('queued', release=release)


def settled_state(hwnd, maximized, trace):
    """IsZoomed can change before the client rectangle has finished resizing."""
    previous = None

    def sample():
        nonlocal previous
        current = geometry(hwnd)
        stable = current == previous
        if not stable:
            trace('state', **current)
        previous = current
        return (stable and current['visible'] and not current['minimized']
                and current['maximized'] == maximized and min(current['client'][2:]) > 0)
    return sample


def wait_for(process, test, description):
    deadline = time.monotonic() + WINDOW_TIMEOUT_SECONDS
    while process.poll() is None and time.monotonic() < deadline:
        value = test()
        if value:
            return value
        time.sleep(.1)
    raise RuntimeError(f'Failed to {description}, exit status {process.poll()}')


def live_windows(binary, output, env, release):
    # Exercise the window procedure on a runner desktop, without moving the system pointer.
    user.SetThreadDpiAwarenessContext(c.c_void_p(-4))
    user.LoadImageW.restype = w.HICON
    icons = {}
    for size in (32, 128):
        reference = user.LoadImageW(None, str(ICON), 1, size, size, 0x10)  # IMAGE_ICON, LR_LOADFROMFILE
        try:
            icons[size] = pixels(reference, size)
        finally:
            user.DestroyIcon(w.HICON(reference))
    result = {}
    with (output / f'window-{release}.log').open('xb') as log, \
            (output / f'actions-{release}.jsonl').open('x', encoding='utf-8') as evidence:
        process = subprocess.Popen([binary], cwd=output, env=env, stdout=log, stderr=subprocess.STDOUT)
        started = time.monotonic()
        operation = 'startup'

        def trace(event, **data):
            entry = dict(operation=operation, event=event, elapsed_ms=round((time.monotonic()-started)*1000, 2), **data)
            print(json.dumps(entry), file=evidence, flush=True)
            print(release, entry, flush=True)

        def window(key):
            found = {}

            @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
            def visit(handle, _):
                pid = w.DWORD()
                hwnd = w.HWND(handle)
                user.GetWindowThreadProcessId(hwnd, c.byref(pid))
                if pid.value == process.pid and user.IsWindowVisible(hwnd):
                    title = c.create_unicode_buffer(256)
                    user.GetWindowTextW(hwnd, title, len(title))
                    if title.value.startswith('GNSScope'):
                        found['workbench'] = hwnd
                    if title.value in ('设置', 'Settings'):
                        found['settings'] = hwnd
                return True

            user.EnumWindows(visit, 0)
            return found.get(key)

        def ready(key):
            hwnd = wait_for(process, lambda: window(key), f'open {key}')
            width, scale = client(hwnd)
            print(f'{key}: visible, client width {width}, scale {scale}', flush=True)
            hashes = {s: pixels(message(hwnd, WM_GETICON, i), s) for i, s in enumerate(icons)}
            require(hashes == icons, f'{key}: unexpected window artwork {hashes}')
            print(f'{key}: 32 px and 128 px window icons match the ICO', flush=True)
            point = position(hwnd, width // 2, round(22 * scale))
            wait_for(process, lambda: message(hwnd, WM_NCHITTEST, 0, point) == HTCAPTION, f'find {key} drag area')
            result[key] = dict(width=width, scale=scale, icons=hashes, actions=['drag-hit'])
            return hwnd

        def transition(key, hwnd, action, hit, expected):
            nonlocal operation, started
            operation, started = f'{key} {action}', time.monotonic()
            if hit is not None:
                caption(hwnd, hit, release, trace)
            else:
                trace('show', **geometry(hwnd))
                require(user.ShowWindowAsync(hwnd, 9), 'Could not request SW_RESTORE after minimize')
            wait_for(process, expected, f'{action} {key}')
            trace('complete', **geometry(hwnd))
            result[key]['actions'].append(action)

        try:
            workbench = ready('workbench')
            open_settings(workbench)
            settings = ready('settings')
            if release == 'captured':
                operation, started = 'UI Automation', time.monotonic()
                result['accessibility'] = accessible_controls(workbench, settings)
                trace('controls', labels=result['accessibility'])
            for key, hwnd in (('settings', settings), ('workbench', workbench)):
                operation = f'{key} initial'
                if user.IsZoomed(hwnd):
                    transition(key, hwnd, 'restore-initial', HTMAXBUTTON, settled_state(hwnd, False, trace))
                require(message(hwnd, WM_NCHITTEST, 0, position(hwnd, client(hwnd)[0] // 2, 1)) == HTTOP,
                        f'{key}: no top resize edge')
                result[key]['actions'].append('resize-hit')
                transition(key, hwnd, 'maximize', HTMAXBUTTON, settled_state(hwnd, True, trace))
                transition(key, hwnd, 'restore', HTMAXBUTTON, settled_state(hwnd, False, trace))
                transition(key, hwnd, 'minimize', HTMINBUTTON, lambda: user.IsIconic(hwnd))
                transition(key, hwnd, 'unminimize', None, settled_state(hwnd, False, trace))
                operation, started = f'{key} close', time.monotonic()
                caption(hwnd, HTCLOSE, release, trace)
                if key == 'settings':
                    wait_for(process, lambda: not user.IsWindowVisible(hwnd), 'close settings')
                else:
                    require(process.wait(timeout=30) == 0, 'Abnormal exit from workbench')
                trace('complete', visible=False)
                result[key]['actions'].append('close')
                print(f'{key}: HWND icons and caption controls passed', flush=True)
        except Exception as error:
            trace('failed', error=str(error), exit_code=process.poll())
            raise
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    output = fresh_directory(args.output_dir)
    user, gdi = c.windll.user32, c.windll.gdi32
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(output / 'runs.sqlite3'))
    env.pop('GNSSCOPE_UPDATE_FAILED', None)
    sizes = artwork(binary)
    frames = layouts(binary, output, env)
    windows = live_windows(binary, output, env, 'nonclient')
    captured = live_windows(binary, output, dict(env, GNSSCOPE_RUNE_LIBRARY=str(output / 'captured.sqlite3')), 'captured')
    accessibility = captured.pop('accessibility')
    save(output / 'summary.json', dict(passed=True, binary=digest(binary), sizes=sizes,
                                      frames=frames, windows=windows, captured=captured, accessibility=accessibility))
