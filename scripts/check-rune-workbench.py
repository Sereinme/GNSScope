"""Smoke-test the packaged macOS workbench against isolated, disposable libraries."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'artifacts/GNSScope Workbench.app/Contents/MacOS/GNSScope'

# --chrome places the native traffic lights at x=16..76 (pitch 23, width 14).
TRAFFIC_LIGHTS_RIGHT = 76.0
TOLERANCE = 1.5
COMPACT_WIDTH = 1080
MACOS = sys.platform == 'darwin'


def inside(element, width, height, name):
    x, y, w, h = element['rect']
    assert x >= 0 and y >= 0 and x + w <= width + TOLERANCE and y + h <= height + TOLERANCE, (name, element['key'])


def check_icon_controls(elements, name):
    """Check rendered descendants, not just the button's accessible name."""
    keys = {e['key']: e for e in elements if e.get('key')}
    icons = ('nav-runs', 'nav-config', 'nav-analysis', 'export', 'commands', 'open-settings', 'theme',
             'new-analysis', 'copy-config', 'rerun', 'events-tab', 'events', 'reference-time',
             'open-iq', 'preset-recording', 'load-settings', 'save-settings', 'configure-draft',
             'first-epoch', 'prev-epoch', 'play', 'next-epoch', 'last-epoch', 'zoom-in', 'zoom-out',
             'runs-pause', 'cancel', 'resume-queue', 'prev-event', 'next-event')
    text_paths = [e['path'] for e in elements if e.get('text')]
    for key in icons:
        if key not in keys:
            continue
        e = keys[key]
        assert e['role'] == 'button' and e.get('label') and e.get('help'), (name, key)
        assert min(e['rect'][2:]) >= 24, (name, key, e['rect'])
        assert not any(p == e['path'] or p.startswith(e['path'] + '/') for p in text_paths), (name, key)


def check_titlebar(elements, name):
    """Keep the title and tools clear of each other and the platform window buttons."""
    keys = {e['key']: e for e in elements if e.get('key') in ('workbench', 'workbench-header')}
    keys.update({e['key']: e for e in elements if e.get('key') and e['path'].startswith('workbench/workbench-header/')})
    width, height = keys['workbench']['rect'][2:]
    bar, logo, commands = keys['workbench-titlebar'], keys['workbench-logo'], keys['commands']
    bar_h = bar['rect'][3]
    assert bar['rect'][1] == 0 and abs(bar_h - 44) <= TOLERANCE and abs(bar['rect'][2] - width) <= TOLERANCE, (name, bar['rect'])
    gear = keys['open-settings']
    assert gear['role'] == 'button' and gear['label'] in ('Settings…', '设置…'), name
    assert gear['rect'][0] >= commands['rect'][0] + commands['rect'][2] - TOLERANCE, name
    for e in (logo, commands, gear):
        inside(e, width, bar_h, name)
        assert abs(e['rect'][1] + e['rect'][3] / 2 - bar_h / 2) <= TOLERANCE, (name, e['key'], 'not centred')
    assert logo['rect'][0] + logo['rect'][2] <= commands['rect'][0] + TOLERANCE, (name, 'logo overlaps commands')
    if MACOS:
        assert logo['rect'][0] >= TRAFFIC_LIGHTS_RIGHT, (name, 'logo under traffic lights')
    assert abs(keys['workbench-header']['rect'][3] - bar_h) <= TOLERANCE, name
    assert ('nav-analysis' in keys) == (width < COMPACT_WIDTH), name
    assert {'nav-runs', 'nav-config', 'signal-heading'} <= keys.keys(), name
    row = [keys[k] for k in ('workbench-logo', 'nav-runs', 'nav-analysis', 'source-type',
                             'signal-heading', 'export', 'commands', 'nav-config', 'open-settings') if k in keys]
    for e in row:
        inside(e, width, bar_h, name)
    for left, right in zip(row, row[1:]):
        assert left['rect'][0] + left['rect'][2] <= right['rect'][0] + TOLERANCE, (name, left['key'], right['key'])


def check_timeline(screen, name, start_ms, span_ms):
    x, y, w, h = screen['timeline-controls']['rect']
    right = x
    for key in ('first-epoch', 'prev-epoch', 'play', 'next-epoch', 'last-epoch', 'play-rate',
                'cursor-time', 'event-legend', 'follow', 'reference-time', 'metric', 'events',
                'zoom-out', 'zoom-level', 'zoom-in'):
        if key not in screen:
            continue
        left, top, width, height = screen[key]['rect']
        assert right <= left + TOLERANCE and left + width <= x + w + TOLERANCE, (name, key)
        assert y <= top + TOLERANCE and top + height <= y + h + TOLERANCE, (name, key)
        right = left + width
    x, y, w, h = screen['timeline']['rect']
    labels = sorted((int(k[6:]), e) for k, e in screen.items() if k.startswith('ruler-'))
    assert len(labels) >= 2 and len({e['text'] for _, e in labels}) == len(labels), name
    # Compare displayed time and physical position against the actual recording window.
    for ms, element in labels:
        assert abs(float(element['text'].removesuffix(' s')) * 1000 - ms) < 0.01, (name, ms)
        left, top, width, _ = element['rect']
        tick = x + 7 + (w - 14) * (ms - start_ms) / span_ms
        assert y + h <= top and x <= left and left + width <= x + w + TOLERANCE, (name, ms)
        anchor = left if tick < x + width / 2 else left + width if tick > x + w - width / 2 else left + width / 2
        assert abs(tick - anchor) < TOLERANCE, (name, ms, tick, anchor)


def main():
    (ROOT / 'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / 'target', prefix='rune-check-') as scratch:
        path = Path(scratch)
        count = 0

        def render(name, *taps, size='1568x900', library=None, settings=False, launch_at=None,
                   escape=False, scale=1, first_tap=0.25, hover=None, dwell=0.45, leave=False,
                   keyboard_focus=False, events=()):
            nonlocal count
            script = path / (name + '.json')
            steps = [dict(t=first_tap + i * 0.55, type='tap', key=k) for i, k in enumerate(taps)]
            if escape:
                steps.append(dict(t=0.32, type='key', name='Escape'))
            at = launch_at if launch_at is not None else 0.9 + len(taps) * 0.55
            if keyboard_focus:
                steps.append(dict(t=0.3, type='key', name='Tab'))
                at = 0.4
            if hover:
                # Start on a known frame. Never fast-forward through the delay with --settle.
                entered = 0.3 + len(taps) * 0.55
                steps.append(dict(t=entered, type='move', key=hover))
                at = entered + dwell
                if leave:
                    steps.append(dict(t=at - 0.05, type='move', key='workbench-logo'))
            steps.extend(events)
            script.write_text(json.dumps(steps))
            tree = path / (name + '.tree.json')
            snapshot = path / (name + '.png')
            env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(path / ((library or name) + '.sqlite3')),
                       GNSSCOPE_SPLASH='1' if launch_at is not None else '0')
            command = [str(BINARY), '--size', size, '--scale', str(scale),
                       '--at', str(at), '--script', str(script),
                       '--tree', str(tree), '--snap', str(snapshot)]
            if not (hover or keyboard_focus or events):
                command.append('--settle')
            if settings:
                command.extend(['--window', 'settings'])
            if MACOS:
                command.append('--chrome')
            run = subprocess.run(command, check=True, env=env, timeout=40, stderr=subprocess.PIPE, text=True)
            if MACOS:
                assert ', 0 overlapping elements' in run.stderr, (name, run.stderr)
            data = json.loads(tree.read_text())
            assert not data['warnings'], (name, data['warnings'])
            for element in data['elements']:
                assert element.get('key') not in ('open-recording', 'open-compact'), name
                if 'workbench-header/' in element.get('path', ''):
                    assert not element.get('text', '').startswith('Open IQ'), name
            if settings:
                keys = {e['key']: e for e in data['elements'] if e.get('key')}
                assert 'settings-window' in keys and 'workbench' not in keys
                w, h = keys['settings-window']['rect'][2:]
                for key in ('settings-title', 'settings-reset', 'settings-done', 'language-en', 'language-zh',
                            'scheme-system', 'scheme-light', 'scheme-dark', 'accent-teal', 'accent-rose'):
                    inside(keys[key], w, h, name)
                if MACOS:
                    assert keys['settings-title']['rect'][0] >= TRAFFIC_LIGHTS_RIGHT
            else:
                check_titlebar(data['elements'], name)
                check_icon_controls(data['elements'], name)
            assert snapshot.stat().st_size > 10000, name
            count += 1
            keys = {e['key']: e for e in data['elements'] if e.get('key')}
            if events and 'timeline-preview-time' in keys:
                preview = keys['timeline-preview-time']
                if preview['opacity'] > 0:
                    assert data['pointer']['cursor'] == 'ew-resize', name
                    x, y, w, h = keys['timeline']['rect']
                    left, top, width, height = keys['timeline-preview']['rect']
                    assert x <= left and left + width <= x + w, name
                    assert y <= top and top + height <= y + h, name
            if keyboard_focus:
                focused = [e for e in keys.values() if e['focused'] and e['focusVisible']]
                assert len(focused) == 1 and focused[0].get('help'), name
                assert data.get('tooltip', {}).get('text') == focused[0]['help'], name
            if hover:
                tip = data.get('tooltip')
                if leave or dwell < 0.35:
                    assert not tip, (name, tip)
                else:
                    assert tip and tip['text'] == keys[hover]['help'], (name, tip, keys[hover].get('help'))
                    inside(dict(tip, key=hover), *keys['workbench']['rect'][2:], name)
            return keys

        for size in ('540x520', '800x720', '1000x760', '1079x760', '1080x760', '1081x760', '1100x800', '1280x800', '1440x900', '1568x900', '1728x1117'):
            screen = render('overview-' + size, size=size)
            assert {'sky-canvas', 'enu-canvas', 'cn0-panel', 'satellite-table', 'timeline'} <= screen.keys(), size
            assert screen['cn0-read-g16']['text'] == '36.2'
            assert screen['cursor-time']['text'] == 'T + 4.000 s'
            assert screen['view-overview']['rect'][1] == screen['view-compare']['rect'][1], size
            check_timeline(screen, size, 0, 12_000)
        # In the 12 s example, ruler-6000 is centered on a printed tick at both widths.
        for size, scale in [('540x520', 1), ('1568x960', 2)]:
            def scrub(case, *events):
                return render('scrub-' + case + '-' + size, size=size, scale=scale, events=events)

            over = dict(t=0.85, type='move', key='ruler-6000')
            for key in ('timeline', 'time-ruler', 'ruler-6000'):
                hovered = scrub(key, dict(over, key=key))
                assert hovered['timeline-preview-time']['text'] == '6.000 s'
                assert hovered['timeline-preview-time']['opacity'] > 0.99
                assert hovered['cursor-time']['text'] == 'T + 4.000 s'
            gone = scrub('leave', dict(over, t=0.3), dict(t=0.7, type='move', key='workbench-logo'))
            assert gone['timeline-preview-time']['opacity'] == 0
            assert not gone['timeline-preview-time'].get('text')
            clicked = scrub('click', dict(t=0.3, type='tap', key='ruler-6000'))
            assert clicked['cursor-time']['text'] == 'T + 6.000 s'
            x, _, width, _ = hovered['timeline']['rect']
            y = hovered['time-ruler']['rect'][1] + 7
            drag = [dict(t=t, type=kind, x=x + 7 + f * (width - 14), y=y)
                    for t, kind, f in [(0.5, 'down', 0.25), (0.65, 'move', 0.75), (0.75, 'up', 0.75)]]
            assert scrub('drag', *drag)['cursor-time']['text'] == 'T + 9.000 s'
            zoom = dict(t=0.2, type='tap', key='zoom-in')
            assert scrub('zoom-drag', zoom, *drag)['cursor-time']['text'] == 'T + 5.500 s'
            reset = scrub('reset', zoom, dict(t=0.55, type='double-click', key='time-ruler'))
            assert reset['zoom-level']['text'] == '1×'
        render('tab-help', keyboard_focus=True)
        render('brief-hover', hover='export', dwell=20 / 60)
        tools = render('export-tooltip', hover='export', dwell=21 / 60)
        render('leave-export', hover='export', leave=True)
        render('narrow-tip', size='540x520', hover='open-settings')
        render('zoom-tip', hover='zoom-in', scale=2)
        render('play-tip', hover='play')
        paused = render('playing-tip', 'play', hover='play')
        assert 'Pause' in paused['play']['help'] and 'Space' in paused['play']['help']
        collapsed = render('collapsed-tip', 'nav-runs', hover='nav-runs')
        assert 'Show' in collapsed['nav-runs']['help'] and 'runs-dock' not in collapsed
        measured = render('marker-tip', 'reference-time', 'next-epoch', hover='reference-time')
        assert 'Clear' in measured['reference-time']['help']
        assert measured['reference-delta']['text'] == 'Δt +0.100 s'
        narrow = render('compact-marker', 'reference-time', 'next-epoch', 'zoom-in', size='540x520')
        assert narrow['reference-delta']['text'] == 'Δt +0.100 s'
        assert narrow['timeline-controls']['rect'][3] <= 30
        assert narrow['zoom-level']['text'] == '2×'
        modifier = '⌘' if MACOS else 'Ctrl'
        for key, shortcut in [('nav-runs', 'B'), ('export', 'E'), ('commands', 'K'),
                              ('nav-config', 'I'), ('open-settings', ','), ('new-analysis', 'N')]:
            tip = ''.join(tools[key]['help'].split())
            assert modifier + shortcut in tip, (key, tip)
        assert 'Export' in tools['export']['help'] and 'CSV' in tools['export']['help']
        assert {'source-type', 'signal-heading', 'metric', 'play-rate', 'zoom-level'} <= tools.keys()
        for page, key in [('iq', 'spectrum-panel'), ('acquisition', 'acquisition-log'),
                          ('tracking', 'tracking-history-panel'), ('navigation', 'navigation-table'),
                          ('observations', 'observations-panel'), ('position', 'position-series'),
                          ('compare', 'compare-table-panel')]:
            screen = render(page, 'view-' + page)
            assert key in screen and screen['cursor-time']['text'] == 'T + 4.000 s', page
        screen = render('pinned', 'view-compare', 'pin-baseline')
        assert 'unpin-baseline' in screen
        assert 'unpin-baseline' not in render('cleared', 'view-compare', 'pin-baseline', 'unpin-baseline')
        lost = render('lost', 'jump-LOSS', *(['next-epoch'] * 5))
        assert lost['cursor-time']['text'] == 'T + 5.700 s'
        assert lost['cn0-read-g16']['text'] == 'LOST' and 'sky-g16' not in lost
        assert 'sat-g16' not in lost and lost['locked-satellite-count']['text'] == '7 tracked'
        gap = render('tracking-gap', 'jump-LOSS', 'view-tracking')
        assert 'tracking-prn-g16' in gap and 'track-g16' not in gap
        assert len([key for key in gap if key.startswith('track-g')]) == 7
        assert 'sky-g16' in render('reacquired', 'jump-REACQ')
        relocked = render('tracking-relocked', 'jump-REACQ', 'view-tracking')
        assert 'track-g16' in relocked and relocked['locked-satellite-count']['text'] == '8 tracked'
        assert 'clear-prn' in render('focus', 'cn0-label-g16')
        assert 'event-list' in render('events', 'events')
        commands = render('commands', 'commands')
        assert commands['command-query']['rect'][2] >= commands['analysis-dock']['rect'][2] - 24
        zoomed = render('ruler-detail', *(['zoom-in'] * 8), size='1568x960', scale=2)
        assert zoomed['zoom-level']['text'] == '256×'
        assert zoomed['ruler-4005']['text'] == '4.005 s'
        check_timeline(zoomed, 'ruler-detail', 3977, 47)
        check_timeline(render('ruler-compact', 'view-compare', size='540x520'), 'ruler-compact', 0, 12_000)
        check_timeline(render('ruler-full', 'nav-runs', 'nav-config'), 'ruler-full', 0, 12_000)
        gear = render('gear', 'commands', 'open-settings')
        assert 'command-query' not in gear and 'timeline' in gear
        draft = render('draft', 'new-analysis')
        assert {'save-settings', 'open-iq', 'choose-data'} <= draft.keys()
        compact = render('compact-draft', 'nav-runs', 'new-analysis', size='800x720')
        assert 'open-iq' in compact
        assert render('play', 'play')['cursor-time']['text'] != 'T + 4.000 s'
        assert render('zoom', 'zoom-in', 'reference-time', 'next-epoch')['cursor-time']['text'] == 'T + 4.100 s'
        assert render('light', 'theme')['theme']['help'].endswith('Light')
        assert render('restored-theme', library='light')['theme']['help'].endswith('Light')
        assert not {'configuration-dock', 'runs-dock'} & render('hidden', 'nav-runs', 'nav-config').keys()
        for name, key in [('demo', 'demo-observations'), ('reference', 'reference-iq')]:
            render(name, key)
            with sqlite3.connect(path / (name + '.sqlite3')) as db:
                outcome, samples, detected, length = db.execute(
                    'SELECT outcome, samples, detected, length(snapshot) FROM analysis_runs').fetchone()
            assert outcome == 'Complete' and length > 0
            if name == 'reference':
                assert (samples, detected) == (160000, 1)
            replay = render('history-' + name, library=name)
            assert replay['run-status']['text'].startswith('Replay') and 'timeline' in replay
            if name == 'reference':
                # The 40 ms reference produces trial measurements before lock can be confirmed.
                with sqlite3.connect(path / (name + '.sqlite3')) as db:
                    epochs = json.loads(db.execute('SELECT snapshot FROM analysis_runs').fetchone()[0])['epochs']
                sats = [sat for epoch in epochs for sat in epoch['telemetry']['satellites']]
                assert any(sat['channel'] == 'Tracking' and sat['doppler'] is not None for sat in sats)
                assert not any(sat['channel'] == 'Healthy' for sat in sats)
                assert replay['locked-satellite-count']['text'] == '0 tracked'
                assert 'cn0-lock-empty' in replay and 'cn0-chart-g01' not in replay
                unconfirmed = render('unconfirmed', 'view-tracking', library=name)
                assert 'tracking-empty' in unconfirmed and 'tracking-prn-g01' not in unconfirmed
                raw = render('unconfirmed-raw', 'view-tracking', 'tracking-raw-toggle', library=name)
                assert 'track-raw-g01' in raw and 'tracking-history' not in raw
        def prefs(name, *taps, size='548x608', library='ui'):
            return render(name, *taps, library=library, settings=True, size=size)

        sweep = render('launch-sweep', size='540x520', launch_at=0.40)
        held = render('launch-held', launch_at=1.18)
        assert held['launch-wordmark']['text'] == 'GNSScope'
        assert held['launch-star']['rect'][2] > sweep['launch-star']['rect'][2]
        if MACOS:
            assert sweep['skip-launch']['rect'][1] >= 44
        # Match the visible SVG canvas, not the smaller titlebar layout slot.
        for size, scale in (('540x520', 1), ('1080x760', 2), ('1568x900', 1)):
            mid = render('flight-' + size, size=size, scale=scale, launch_at=1.4)
            dock = render('land-' + size, size=size, scale=scale, launch_at=1.66)
            x, y, w, h = mid['launch-mark']['rect']
            gx, gy, gw, gh = dock['workbench-glyph']['rect']
            ax, ay, aw, ah = mid['launch-art']['rect']
            assert gx + gw / 2 < x + w / 2 < ax + aw / 2, size
            assert gy + gh / 2 < y + h / 2 < ay + ah / 2, size
            assert gw < w < held['launch-mark']['rect'][2] and w == h, size
            assert 0 < mid['launch-backdrop']['layerOpacity'] < 1, size
            assert dock['launch-backdrop']['layerOpacity'] == 0, size
            for frame in (mid, dock):
                assert frame['workbench-glyph']['layerOpacity'] == 0, size
                assert frame['launch-mark']['layerOpacity'] == 1, size
            assert dock['launch-mark']['rect'] == dock['workbench-glyph']['rect'], size
        for screen in (render('launch-end', launch_at=1.8),
                       render('launch-skip-flight', 'skip-launch', launch_at=1.55, first_tap=1.4),
                       render('launch-esc', launch_at=0.6, escape=True),
                       render('launch-skip', 'skip-launch', launch_at=0.6)):
            assert 'launch-screen' not in screen and 'open-iq' not in screen
            assert screen['workbench-glyph']['layerOpacity'] == 1
            assert screen['cursor-time']['text'] == 'T + 4.000 s'
        prefs('disable-launch', 'pref-launch', library='motion')
        assert 'launch-screen' not in render('motion-off', library='motion', launch_at=0.6)
        prefs('enable-launch', 'pref-launch', 'scheme-light', 'language-zh', library='motion')
        assert render('motion-on', library='motion', launch_at=0.6)['skip-launch']['label'] == '跳过开屏动画'

        default = prefs('settings')
        assert default['settings-title']['text'] == 'Settings'
        assert default['active-accent']['text'] == 'Teal'
        prefs('small-settings', size='490x400')
        colors = set()
        for accent in ('blue', 'green', 'rose', 'violet', 'teal'):
            selected = prefs('accent-' + accent, 'accent-' + accent)
            assert selected['active-accent']['text'].lower() == accent
            colors.add(selected['settings-done']['fill'])
        assert len(colors) == 5
        prefs('system', 'scheme-system')
        assert render('system-main', library='ui')['theme']['help'].endswith('System')
        changed = prefs('settings-zh', 'language-zh', 'scheme-light', 'accent-violet', 'pref-events')
        assert changed['settings-title']['text'] == '设置'
        assert changed['active-accent']['text'] == '紫藤'
        assert prefs('restored-settings')['settings-title']['text'] == '设置'
        zh = render('zh-main', library='ui')
        assert zh['workbench']['fill'] == changed['settings-window']['fill'] != default['settings-window']['fill']
        assert zh['nav-runs']['fill'] != tools['nav-runs']['fill']
        tip = render('zh-export-tip', hover='export', library='ui')['export']['help']
        assert '导出' in tip and 'CSV' in tip and modifier + 'E' in ''.join(tip.split())
        assert '设置' in render('zh-tip-compact', hover='open-settings', size='540x520', library='ui')['open-settings']['help']
        assert zh['theme']['help'].endswith('浅色') and zh['cn0-read-g16']['text'] == '36.2'
        assert 'event-legend' not in zh and zh['source-type']['text'] == '模拟数据'
        tabs = dict(overview='总览', iq='信号', acquisition='捕获', tracking='跟踪', navigation='导航',
                    observations='观测量', position='定位', compare='对比')
        for key, title in tabs.items():
            page = render('zh-' + key, 'view-' + key, library='ui')
            assert page['view-' + key]['label'] == title and page['cursor-time']['text'] == 'T + 4.000 s'
        assert render('zh-lost', 'jump-LOSS', library='ui')['cn0-read-g16']['text'] == '失锁'
        assert render('zh-new', 'new-analysis', library='ui')['open-iq']['label'] == '选择 IQ…'
        assert render('zh-compact', size='540x520', library='ui')['open-settings']['label'] == '设置…'
        render('zh-tab-help', keyboard_focus=True, library='ui', size='540x520')
        marked = render('zh-compact-marker', 'reference-time', 'next-epoch', 'zoom-in', size='540x520', library='ui')
        assert marked['timeline-controls']['rect'][3] <= 30
        assert marked['reference-time']['help'] == '清除 A'
        assert marked['cursor-time']['text'] == 'T + 4.100 s'
        assert marked['reference-delta']['text'] == 'Δt +0.100 s'
        assert prefs('english', 'language-en')['settings-title']['text'] == 'Settings'
        reset = prefs('defaults', 'settings-reset')
        assert reset['active-accent']['text'] == 'Teal'
        original = render('defaults-main', library='ui')
        assert original['theme']['help'].endswith('Dark') and 'event-legend' in original
        prefs('disable-reopen', 'pref-restore', library='demo')
        assert render('no-reopen', library='demo')['run-status']['text'] == 'Preview'
        prefs('enable-reopen', 'pref-restore', library='demo')
        assert render('reopen', library='demo')['run-status']['text'].startswith('Replay')
        with sqlite3.connect(path / 'demo.sqlite3') as db:
            assert db.execute('SELECT COUNT(*) FROM analysis_runs').fetchone()[0] == 1
        print(f'{count} native rendering checks passed')


if __name__ == '__main__':
    main()
