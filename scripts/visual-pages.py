"""Reproduce the twelve desktop pages on a fixed, isolated G16 demo replay."""
import argparse
import concurrent.futures
import hashlib
import itertools
import json
import os
import shutil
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
        assert sha(package) == '5c4ab80c9486090994b118bf5c3963b85fb4f91e3e8a5e67be5a7eca916c3fb4'
        with zipfile.ZipFile(package) as z:
            z.extract('GNSScope.exe', root)
        exe = root / 'GNSScope.exe'
        assert sha(exe) == 'a4369fe9c69dc0a1917a0d6eaefbb533b407ff87379cf06dce461ed13a74be4c'
    else:
        assert sys.platform == 'linux'
        package = root / 'GNSScope-v0.8.9-linux-x86_64.deb'
        assert sha(package) == 'dbf5b46970e5e6117e612f1eaa257af8fe02d1293b886c5cfc762dbbc677f606'
        subprocess.run(['dpkg-deb', '--extract', package, root / 'extracted'], check=True)
        exe = root / 'extracted/usr/bin/gnsscope'
        assert sha(exe) == '6e73173bfd9a18d5d7e2e358c226b496c7d2102e1e574e2e450e15655d51f139'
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
        if isinstance(key, dict):
            events.append(dict(key, t=.25 + .75 * index))
            continue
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


def run(binary, out, percent, quick=False, group=None):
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
    for language, theme in ([group] if group else itertools.product(('English', 'zh-Hans'), ('Dark', 'Light'))):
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
    assert not summary['errors'] and len(summary['cases']) == (20 if quick else 48 if group else 192)
    return summary


def panes_and_drafts(binary, out, percent):
    out.mkdir(parents=True)
    db = out / 'history.sqlite3'
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0')
    if sys.platform == 'linux':
        (out / 'xdg').mkdir(mode=0o700)
        env['XDG_RUNTIME_DIR'] = str(out / 'xdg')
        env.pop('DISPLAY', None)
        env.pop('WAYLAND_DISPLAY', None)
    render(binary, out, env, 'seed', (1568, 900), 1, ['configuration-tab', 'demo-observations', 'ready'])
    summary = dict(run=archive(db), binary=sha(binary), percent=percent, cases={}, errors={})
    for lang, theme in itertools.product(('English', 'zh-Hans'), ('Dark', 'Light')):
        for band in ('l1ca', 'l1c', 'l2c', 'l5', 'b1i'):
            name = f'{lang[:2]}-{theme.lower()}-250-{band}'
            configure(db, lang, theme, 'Overview')
            with closing(sqlite3.connect(db)) as c, c:
                c.execute('insert or replace into workbench_preferences(name,value) values(?,?)',
                          ('layout', json.dumps([True, True, False, 238, 250])))
            steps = ['ready','new-analysis'] + (['signal-'+band] if band != 'l1ca' else [])
            tree = render(binary, out, env, name, (1280, 760), percent / 100, steps)
            elems = tree['elements']
            keyed = {e['key']:e for e in elems if e.get('key')}
            assert not tree['warnings'] and keyed['configuration-dock']['rect'][2] == 250
            assert band+'-configuration' in keyed and not keyed['start-analysis']['focusable']
            rows = [e for e in elems if '/config-row-' in e['path']]
            editors = [e for e in rows if e['role']=='textbox']
            labels = [e for e in rows if e.get('text') and not e.get('key')]
            units = [e for e in labels if e['text']=='dB-Hz']
            assert len(editors) == {'l1ca':20,'l1c':22,'b1i':22,'l2c':24,'l5':24}[band]
            assert len(units)== (2 if band in ('l2c','l5') else 1)
            issues = [(e.get('text'),e['rect']) for e in rows if e.get('textCut') or e['rect'][3]>28.1]
            issues += [(e.get('key'),e['rect']) for e in editors if e['rect'][2:]!=[76,28] or e['radius']!=6]
            if issues:
                summary['errors'][name] = issues
                print(name,issues,flush=True)
            summary['cases'][name] = dict(editors=len(editors),units=len(units))
    for lang, theme in [('English','Dark'), ('zh-Hans','Light')]:
        for page, table in [('Observations','satellite'), ('Tracking','tracking'), ('Navigation','navigation'), ('Compare','compare')]:
            configure(db, lang, theme, page)
            steps = ['ready'] + (['pin-baseline'] if page=='Compare' else [])
            scope = table + '-table'
            initial = out.parent / f'{lang[:2]}-{theme.lower()}-540-view-{VIEWS[page]}' / 'tree.json'
            start = json.loads(initial.read_bytes())
            keys = {e['key']:e for e in start['elements'] if e.get('key')}
            y = keys[scope+'-next']['rect'][1]
            if y > 120:
                steps.append(dict(type='scroll', x=5, y=128, dy=92-y))
            for action in ('next','prev'):
                name = f'{lang[:2]}-{theme.lower()}-540-{scope}-{action}'
                steps.append(scope+'-'+action)
                try:
                    tree = render(binary, out, env, name, (540,520), percent / 100, steps)
                    keys = {e['key']:e for e in tree['elements'] if e.get('key')}
                    assert not tree['warnings'] and keys['cursor-time']['text']=='T + 4.100 s'
                    assert keys[scope+'-'+action]['inert'] and keys[scope+'-'+action]['rect'][1] < 150
                    assert keys[scope+('-next' if action=='prev' else '-prev')]['focusable']
                    x,y,w,h = keys[scope+'-scroll']['rect']
                    tx,_,tw,_ = keys[scope]['rect']
                    assert abs((tx-x) if action=='prev' else (tx+tw-x-w)) < .6
                    labels = {e['path']:e for e in tree['elements'] if e.get('text') and '/'+scope+'/' in e['path']}
                    shown = []
                    for path,e in labels.items():
                        left,_,width,_ = e['rect']
                        if left+width>x+.5 and left<x+w-.5:
                            assert left>=x-.5 and left+width<=x+w+.5, (e['text'],e['rect'])
                            shown.append(path)
                    if action=='next':
                        last = set(shown)
                    else:
                        assert last | set(shown) == labels.keys()
                    with closing(sqlite3.connect(db.as_uri()+'?mode=rw',uri=True)) as c:
                        location = json.loads(c.execute("select value from workbench_preferences where name='analysis_workspace'").fetchone()[0])['location']
                    assert len(shown)>3 and location['left']['prn']==16 and location['cursor']==41
                    summary['cases'][name] = dict(labels=len(labels),shown=len(shown))
                except Exception:
                    summary['errors'][name] = traceback.format_exc()
                    print(name,traceback.format_exc(),flush=True)
    assert sha(binary)==summary['binary'] and archive(db)==summary['run']
    (out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
    assert not summary['errors'] and len(summary['cases'])==36


def split_views(binary, out, percent):
    out.mkdir(parents=True)
    db = out / 'split.sqlite3'
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0')
    if sys.platform == 'linux':
        (out / 'xdg').mkdir(mode=0o700)
        env['XDG_RUNTIME_DIR'] = str(out / 'xdg')
        env.pop('DISPLAY', None)
        env.pop('WAYLAND_DISPLAY', None)
    size = (1568, 900)
    render(binary, out, env, 'seed', size, 1, ['configuration-tab', 'demo-observations', 'ready'])
    summary = dict(run=archive(db), binary=sha(binary), percent=percent, cases={})
    location = dict(active='Right', cursor=41, events=False,
                    left=dict(page='Tracking', prn=31, single_tracking=True),
                    right=dict(page='Observations', prn=16, single_tracking=False))
    for palette, theme in itertools.product(('Graphite', 'ClassicBlue'), ('Dark', 'Light')):
        lang = 'English' if theme == 'Dark' else 'zh-Hans'
        with closing(sqlite3.connect(db)) as c, c:
            c.executemany('insert or replace into workbench_preferences(name,value) values(?,?)', [
                ('interface', json.dumps(dict(language=lang, scheme=theme, palette=palette))),
                ('analysis_workspace', json.dumps(dict(location=location, run_id=1, version=1)))])
        steps = ['ready']
        for i, action in enumerate(('first', 'wheel', 'back')):
            name = f'{palette}-{theme}-{action}'
            tree = render(binary, out, env, name, size, percent/100, steps)
            keys = {e['key']:e for e in tree['elements'] if e.get('key')}
            assert not tree['warnings'] and keys['cursor-time']['text']=='T + 4.100 s'
            assert keys['tracking-single-prn-value']['text']=='G31' and keys['inspector-prn']['text']=='G16'
            view = keys['right-satellite-table-scroll']['rect']
            x, y, width, height = view
            tx, _, tw, _ = keys['satellite-table']['rect']
            assert tw>width and abs(tx + tw-x-width if i==1 else tx-x)<.6
            assert keys['right-satellite-table-next']['inert'] == (i==1)
            assert keys['right-satellite-table-prev']['inert'] == (i!=1)
            g03, = [e['color'] for e in tree['elements'] if e.get('text')=='G03' and '/sat-g03/' in e['path']]
            assert keys['inspector-prn']['color']==('#9c3a10ff' if theme=='Light' else '#eaa48cff')
            fingerprint = [(keys[k]['rect'], keys[k].get('text')) for k in (
                'tracking-single-canvas', 'tracking-single-prn-value', 'tracking-single-time-value',
                'tracking-single-cn0-value', 'inspector-time', 'cursor-time','right-satellite-table-scroll')]
            if not i:
                initial = fingerprint
                steps.append(dict(type='wheel', x=x+width/2, y=y+height/2, dx=-700, dy=0))
            else:
                assert fingerprint==initial
                steps.append('right-satellite-table-prev')
            summary['cases'][name] = dict(background=keys['workbench']['fill'], muted=g03, offset=round(x-tx,2),
                                          chart=keys['tracking-single-canvas']['rect'])
    assert sha(binary)==summary['binary'] and archive(db)==summary['run']
    assert len(summary['cases'])==12
    (out/'summary.json').write_text(json.dumps(summary,indent=2), encoding='utf-8')


def matrix(binary, out, percent):
    # Windows cold launches are slow. Give each language/theme pair its own process library.
    groups = list(itertools.product(('English', 'zh-Hans'), ('Dark', 'Light')))
    with concurrent.futures.ThreadPoolExecutor(4 if sys.platform=='win32' else 2) as pool:
        jobs = [(out/f'part{i}', pool.submit(run, binary, out/f'part{i}', percent, False, group))
                for i,group in enumerate(groups)]
        summary = None
        for part, job in jobs:
            data = job.result()
            if summary is None:
                summary = dict(data,cases={})
            for key in ('run','binary','platform','percent'):
                assert summary[key] == data[key]
            for key in data['cases']:
                assert key not in summary['cases']
                shutil.move(part / key, out / key)
            summary['cases'].update(data['cases'])
    assert len(summary['cases'])==192 and not summary['errors']
    (out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
    panes_and_drafts(binary, out/'extra', percent)
    split_views(binary, out/'split', percent)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('percent', type=int, choices=(100, 125, 150, 200))
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--out', type=Path, default=Path('target/qa/visual'))
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--quick', action='store_true')
    modes.add_argument('--extra', action='store_true')
    modes.add_argument('--split', action='store_true')
    modes.add_argument('--matrix', action='store_true', help='Include the five drafts, table paging and split panes')
    args = parser.parse_args()
    exe = args.binary.resolve(strict=True) if args.binary else candidate()
    if args.split:
        split_views(exe,args.out.resolve()/'split',args.percent)
    elif args.extra:
        panes_and_drafts(exe,args.out.resolve()/'extra',args.percent)
    elif args.binary and not args.matrix:
        run(exe, args.out.resolve(), args.percent, args.quick)
    else:
        matrix(exe,args.out.resolve(),args.percent)
