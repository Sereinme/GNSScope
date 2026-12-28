"""Reproduce the twelve desktop pages on a fixed, isolated G16 demo replay."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import time
import traceback
import zipfile
from contextlib import closing

VIEWS = dict(Overview='overview', Signal='iq', Acquisition='acquisition', Tracking='tracking',
             Navigation='navigation', Observations='observations', Position='position', Compare='compare')
PREFS = ('general', 'appearance', 'updates', 'about')
SIZES = ((540, 520), (1568, 900), (1080, 700), (1079, 700), (1081, 700))
SETTINGS = ((490, 400), (744, 488))


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def candidate():
    assert os.environ['GITHUB_REF'] == 'refs/heads/qa/089-visual'
    assert os.environ['GNSSCOPE_TEST_HOST'] == 'github-hosted'
    root = Path(os.environ['RUNNER_TEMP']) / 'candidate'
    if sys.platform == 'win32':
        package = root / 'GNSScope-v0.8.9-windows-x86_64-portable.zip'
        assert sha(package) == '13e0473b7c044d75ca0fbe19eef670646ea10eee2bb9e60fc4ed514955581323'
        with zipfile.ZipFile(package) as z:
            z.extract('GNSScope.exe', root)
        exe = root / 'GNSScope.exe'
        assert sha(exe) == '5b24d21a1b1aa789531b82505f3fbb6493bbfe17a08a2ad2799e51acf68d02d3'
    else:
        assert sys.platform == 'linux'
        package = root / 'GNSScope-v0.8.9-linux-x86_64.deb'
        assert sha(package) == '224cf035e2db5a53f57bd504c5a7a07f3ec7200abce1281925d8b24e47b95de6'
        subprocess.run(['dpkg-deb', '--extract', package, root / 'extracted'], check=True)
        exe = root / 'extracted/usr/bin/gnsscope'
        assert sha(exe) == 'b53e360fedb345357e5f6ade17ee3ef1b6cba6611c69b5c9a46eb04204a40d6b'
    return exe


def archive(db):
    with closing(sqlite3.connect(db.as_uri() + '?mode=rw', uri=True)) as c:
        assert c.execute('pragma integrity_check').fetchone() == ('ok',)
        assert not c.execute("select * from workbench_preferences where name='pending'").fetchall()
        row, = c.execute('select id,source,outcome,settings,snapshot from analysis_runs').fetchall()
        assert row[0] == 1 and json.loads(row[1]) == 'Demo' and row[2] == 'Complete'
        return hashlib.sha256(json.dumps(row).encode()).hexdigest()


def configure(db, language, scheme, page):
    location = dict(active='Left', cursor=41, events=False, right=None,
                    left=dict(page=page, prn=16, single_tracking=False))
    with closing(sqlite3.connect(db)) as c, c:
        c.executemany('insert or replace into workbench_preferences(name,value) values(?,?)', [
            ('interface', json.dumps(dict(language=language, scheme=scheme))),
            ('analysis_workspace', json.dumps(dict(location=location, run_id=1, version=1))),
        ])


def render(binary, out, env, name, size, scale, steps, settings=False):
    path = out / name
    path.mkdir()
    events = []
    for index, key in enumerate(steps):
        item = dict(type='tap', key=key, wait_s=25) if key != 'ready' else dict(
            type='mark', key='timeline-annotations', name='loaded', wait_s=25)
        events.append(dict(item, t=.25 + .75 * index))
    (path / 'script.json').write_text(json.dumps(events), encoding='utf-8')
    command = [binary, '--size', '%dx%d' % size, '--scale', str(scale), '--fps', '4', '--settle',
               '--script', 'script.json', '--at', str(1 + .75 * len(events)), '--tree', 'tree.json', '--snap', 'screen.png']
    if settings:
        command.extend(['--window', 'settings'])
    if sys.platform == 'darwin':
        command.append('--chrome')
    with (path / 'run.log').open('xb') as log:
        subprocess.run(command, cwd=path, env=env, stdout=log, stderr=log, check=True, timeout=160)
    if sys.platform == 'darwin':
        assert b'0 overlapping elements' in (path / 'run.log').read_bytes()
    tree = json.loads((path / 'tree.json').read_bytes())
    assert tree['scale'] == scale and all(abs(x-y) < 1 for x,y in zip(size, tree['viewport']))
    png = (path / 'screen.png').read_bytes()
    assert png.startswith(b'\x89PNG') and len(png) > 4096
    assert all(abs(x * scale - y) <= 1 for x,y in zip(size, struct.unpack_from('>II', png, 16)))
    return tree


def run(binary, out, percent, quick=False):
    out.mkdir(parents=True)
    db = out / 'history.sqlite3'
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0')
    env.pop('GNSSCOPE_UPDATE_FAILED', None)
    if sys.platform == 'linux':
        (out / 'xdg').mkdir(mode=0o700)
        env['XDG_RUNTIME_DIR'] = str(out / 'xdg')
        for key in ('DISPLAY', 'WAYLAND_DISPLAY'):
            env.pop(key, None)
    render(binary, out, env, 'seed', (1568, 900), 1, ['configuration-tab', 'demo-observations', 'ready'])
    summary = dict(platform=sys.platform, percent=percent, binary=sha(binary), run=archive(db), cases={}, errors={})
    started = time.monotonic()
    for language, theme in itertools.product(('English', 'zh-Hans'), ('Dark', 'Light')):
        for size in (*SIZES, *SETTINGS):
            if quick and (size not in (SIZES[0], SIZES[2], SETTINGS[0]) or language != 'English' or theme != 'Dark'):
                continue
            settings = size in SETTINGS
            for page in PREFS if settings else VIEWS:
                key = 'settings-' + page if settings else 'view-' + VIEWS[page]
                name = f'{language[:2]}-{theme.lower()}-{size[0]}-{key}'
                try:
                    configure(db, language, theme, 'Overview' if settings else page)
                    steps = [key] if settings else ['ready'] + (['pin-baseline'] if page == 'Compare' else [])
                    tree = render(binary, out, env, name, size, percent / 100, steps, settings)
                    el = tree['elements']
                    s = {e['key']: e for e in el if e.get('key')}
                    assert not tree['warnings'], tree['warnings']
                    root = s['settings-window' if settings else 'workbench']
                    assert root['fill'] == ('#111214ff' if theme == 'Dark' else '#f2f2f4ff')
                    assert s[key].get('itemSelected') or s[key].get('selected'), s[key]
                    if settings:
                        assert s['settings-title']['text'] == ('Settings' if language == 'English' else '设置')
                    else:
                        assert s['cursor-time']['text'] == 'T + 4.100 s' and key + '-selection' in s
                        assert s['view-tracking']['label'] == ('Tracking' if language == 'English' else '跟踪')
                        if 'inspector-prn' in s:
                            assert s['inspector-prn']['text'] == 'G16'
                    summary['cases'][name] = dict(elements=len(el), cuts=sum(bool(e.get('textCut')) for e in el))
                except Exception:
                    summary['errors'][name] = traceback.format_exc()
                    if len(summary['errors']) <= 2:
                        print(name, traceback.format_exc(), flush=True)
            print(name, len(summary['cases']), len(summary['errors']), round(time.monotonic()-started, 2), flush=True)
    assert sha(binary) == summary['binary'] and archive(db) == summary['run']
    (out / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
    assert not summary['errors'] and len(summary['cases']) == (20 if quick else 192)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('percent', type=int, choices=(100, 125, 150, 200))
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--out', type=Path, default=Path('target/qa/visual'))
    parser.add_argument('--quick', action='store_true')
    args = parser.parse_args()
    run(args.binary.resolve(strict=True) if args.binary else candidate(), args.out.resolve(), args.percent, args.quick)
