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


def check_titlebar(elements, name):
    """Titlebar invariants everywhere; navigation layout depends on the compact/wide breakpoint."""
    keys = {e['key']: e for e in elements if e.get('key') == 'workbench'}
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
    if width < COMPACT_WIDTH:  # navigation and export on a second row
        row = [keys[k] for k in ('nav-runs', 'nav-analysis', 'nav-config', 'export')]
        for e in row:
            inside(e, width, height, name)
            assert e['rect'][1] >= bar_h - TOLERANCE, (name, e['key'], 'not on second row')
        assert row[0]['rect'][0] <= 24, (name, 'second row not left aligned')
        for left, right in zip(row, row[1:]):
            assert left['rect'][0] + left['rect'][2] <= right['rect'][0] + TOLERANCE, (name, left['key'], 'out of order')
    else:  # navigation lives in the titlebar; export depends on the page
        assert 'nav-analysis' not in keys, name
        assert {'nav-runs', 'nav-config'} <= keys.keys(), name
        for key in ('nav-runs', 'nav-config', 'export'):
            if key in keys:
                inside(keys[key], width, bar_h, name)


def main():
    (ROOT / 'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / 'target', prefix='rune-check-') as scratch:
        path = Path(scratch)
        count = 0

        def render(name, *taps, size='1568x900', library=None, settings=False, launch_at=None, escape=False):
            nonlocal count
            script = path / (name + '.json')
            steps = [dict(t=0.25 + i * 0.55, type='tap', key=k) for i, k in enumerate(taps)]
            if escape:
                steps.append(dict(t=0.32, type='key', name='Escape'))
            script.write_text(json.dumps(steps))
            tree = path / (name + '.tree.json')
            snapshot = path / (name + '.png')
            env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(path / ((library or name) + '.sqlite3')),
                       GNSSCOPE_SPLASH='1' if launch_at is not None else '0')
            at = launch_at if launch_at is not None else 0.9 + len(taps) * 0.55
            command = [str(BINARY), '--size', size, '--scale', '1', '--settle',
                       '--at', str(at), '--script', str(script),
                       '--tree', str(tree), '--snap', str(snapshot)]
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
            assert snapshot.stat().st_size > 10000, name
            count += 1
            return {e['key']: e for e in data['elements'] if e.get('key')}

        for size in ('540x520', '800x720', '1000x760', '1079x760', '1080x760', '1081x760', '1100x800', '1280x800', '1440x900', '1568x900', '1728x1117'):
            screen = render('overview-' + size, size=size)
            assert {'sky-canvas', 'enu-canvas', 'cn0-panel', 'satellite-table', 'timeline'} <= screen.keys(), size
            assert screen['cn0-read-g16']['text'] == '36.2'
            assert screen['cursor-time']['text'] == 'T + 4.000 s'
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
        assert 'sky-g16' in render('reacquired', 'jump-REACQ')
        assert 'clear-prn' in render('focus', 'cn0-label-g16')
        assert 'event-list' in render('events', 'events')
        assert 'command-query' in render('commands', 'commands')
        gear = render('gear', 'commands', 'open-settings')
        assert 'command-query' not in gear and 'timeline' in gear
        draft = render('draft', 'new-analysis')
        assert {'save-settings', 'open-iq', 'choose-data'} <= draft.keys()
        compact = render('compact-draft', 'nav-runs', 'new-analysis', size='800x720')
        assert 'open-iq' in compact
        assert render('play', 'play')['cursor-time']['text'] != 'T + 4.000 s'
        assert render('zoom', 'zoom-in', 'reference-time', 'next-epoch')['cursor-time']['text'] == 'T + 4.100 s'
        assert render('light', 'theme')['theme']['text'] == 'Light'
        assert render('restored-theme', library='light')['theme']['text'] == 'Light'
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
        def prefs(name, *taps, size='548x608', library='ui'):
            return render(name, *taps, library=library, settings=True, size=size)

        sweep = render('launch-sweep', size='540x520', launch_at=0.40)
        held = render('launch-held', launch_at=1.18)
        assert held['launch-wordmark']['text'] == 'GNSScope'
        assert held['launch-star']['rect'][2] > sweep['launch-star']['rect'][2]
        if MACOS:
            assert sweep['skip-launch']['rect'][1] >= 44
        for screen in (render('launch-end', launch_at=1.8),
                       render('launch-esc', launch_at=0.6, escape=True),
                       render('launch-skip', 'skip-launch', launch_at=0.6)):
            assert 'launch-screen' not in screen and 'open-iq' not in screen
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
        assert render('system-main', library='ui')['theme']['text'] == 'System'
        changed = prefs('settings-zh', 'language-zh', 'scheme-light', 'accent-violet', 'pref-events')
        assert changed['settings-title']['text'] == '设置'
        assert changed['active-accent']['text'] == '紫藤'
        assert prefs('restored-settings')['settings-title']['text'] == '设置'
        zh = render('zh-main', library='ui')
        assert zh['workbench']['fill'] == changed['settings-window']['fill'] != default['settings-window']['fill']
        assert zh['new-analysis']['fill'] == changed['settings-done']['fill']
        assert zh['theme']['text'] == '浅色' and zh['cn0-read-g16']['text'] == '36.2'
        assert 'event-legend' not in zh and zh['source-type']['text'] == '模拟数据'
        tabs = dict(overview='总览', iq='信号', acquisition='捕获', tracking='跟踪', navigation='导航',
                    observations='观测量', position='定位', compare='对比')
        for key, title in tabs.items():
            page = render('zh-' + key, 'view-' + key, library='ui')
            assert page['view-' + key]['label'] == title and page['cursor-time']['text'] == 'T + 4.000 s'
        assert render('zh-lost', 'jump-LOSS', library='ui')['cn0-read-g16']['text'] == '失锁'
        assert render('zh-new', 'new-analysis', library='ui')['open-iq']['label'] == '选择 IQ…'
        assert render('zh-compact', size='540x520', library='ui')['open-settings']['label'] == '设置…'
        assert prefs('english', 'language-en')['settings-title']['text'] == 'Settings'
        reset = prefs('defaults', 'settings-reset')
        assert reset['active-accent']['text'] == 'Teal'
        original = render('defaults-main', library='ui')
        assert original['theme']['text'] == 'Dark' and 'event-legend' in original
        prefs('disable-reopen', 'pref-restore', library='demo')
        assert render('no-reopen', library='demo')['run-status']['text'] == 'Preview'
        prefs('enable-reopen', 'pref-restore', library='demo')
        assert render('reopen', library='demo')['run-status']['text'].startswith('Replay')
        with sqlite3.connect(path / 'demo.sqlite3') as db:
            assert db.execute('SELECT COUNT(*) FROM analysis_runs').fetchone()[0] == 1
        print(f'{count} native rendering checks passed')


if __name__ == '__main__':
    main()
