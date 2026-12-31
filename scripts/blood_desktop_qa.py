#!/usr/bin/env python3
"""Drive Blood window input, queue and exports with an isolated task library."""

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile

from blood_qa import CASES, ROOT, db_session, require


def fixture(root):
    # Use the existing independent code table without running its generator.
    table = (ROOT / 'crates/gnss-data/src/prn_codes.inl').read_text()
    code = re.findall(r'-?1\b', table.split('// PRN 4\n')[1].split('],')[0])
    require(len(code) == 1023, 'reference C/A table')
    iq = root / '中文路径 G04.iq'
    block = b''.join(struct.pack('bb', 60 * int(x), 0) * 2 for x in code)
    with iq.open('xb') as f:
        for _ in range(2013):
            f.write(block)
    return ['L1CA', iq, '--rate', '2046000', '--prns', '4,9', '--interval-ms', '20', '--duration-ms', '2013', '--profile']


def exercise(binary, root, frames, threads, recording=None):
    db = root / '分析库.sqlite3'
    env = dict(os.environ, BLOOD_THREADS=str(threads))

    def call(command, *args, fail=False):
        result = subprocess.run([binary, '--' + command, db, *map(str, args)],
                                env=env, capture_output=True, timeout=240)
        require(result.returncode == (2 if fail else 0), (command, result.returncode, result.stderr[:500]))
        return result.stdout

    options = fixture(root)
    runs = json.loads(call('probe-jobs', *options))
    require([(r['id'], r['phase'], r['summary']['epochs']) for r in runs] ==
            [(4, 'Complete', 101), (3, 'Cancelled', 0), (2, 'Complete', 101), (1, 'Cancelled', 0)], 'jobs')
    call('probe-jobs', *options, fail=True)
    require(json.loads(call('jobs')) == runs, 'restart')
    for i in [4, 2]:
        call('verify', i)
    require(call('replay', 4) == call('replay', 2), 'background results changed during export')
    with Path(str(db)+'.csv').open() as f:
        rows = list(csv.DictReader(f))
        require(len(rows) == 202 and {r['run_id'] for r in rows} == {'4'}, 'exported the wrong run')
    require(not Path(f'{db}.invalid.json').exists(), 'partial range was accepted')
    manifest = json.loads(Path(f'{db}.study.json').read_text())
    require(manifest['counts'] == dict(saved=5, failed=0, conflict=0, cancelled=0) and
            all((root / item['file']).is_file() for item in manifest['items']), 'incomplete batch')
    document = json.loads(Path(f'{db}.study-figure.json').read_text())
    h = document['metadata']
    require(h['metric'] == 'Cn0' and h['recipe']['selection']['base'] == 2 and h['style']['mono'] and
            h['style']['width'] == 960 and h['style']['horizontal'] == dict(lo=0, hi=1.5) and
            all(row['x'] <= 1.5 for series in document['rows'] for row in series), 'figure changed in flight')
    trace = json.loads(Path(f'{db}.trace.json').read_text())
    require(trace['metadata']['sources'][0]['id'] == 4 and len(trace['rows']) == 1 and len(trace['rows'][0]) == 101 and
            trace['metadata']['diagnostic']['prn'] == 4 and trace['metadata']['diagnostic']['plot'] == 'Cn0', 'wrong trace')
    with db_session(db) as conn:
        value = conn.execute('select value from preferences where name=?', ('workbench.v1',)).fetchone()[0]
        prefs = json.loads(value)
        selection = json.loads(conn.execute('select value from preferences where name=?', ('experiments.v1',)).fetchone()[0])
        require(selection['ids'] == [4, 2] and selection['base'] == 2 and not selection['origins'], 'experiment settings')
        require('6378137' not in json.dumps(selection) and 'reference' not in selection, 'session-only reference persisted')
        saved = json.loads(conn.execute('select value from preferences where name=?', ('figures.v1',)).fetchone()[0])
        require(saved == dict(axes=h['axes'], style=h['style']), 'unexpected figure preferences')
        require('invalid' not in value and not prefs['zh'] and not prefs['dark'] and 'system_theme' not in prefs and
                prefs['last'] == 4, 'preferences')
        loc = prefs['checkpoints'][-1]['location']
        require(loc['pin'] == 1 and loc['pin_prn'] == 4 and loc['epoch'] == 2 and loc['split'] and loc['side'] == 1, 'workspace')
        require(loc.get('timeline') == 'Strength' and prefs.get('hide_events'), 'timeline preferences')
        layout = prefs['layouts'][0]
        require(len(prefs['layouts']) == 1 and layout['title'] == '接收机布局' and
                [item['title'] for item in prefs['presets']] == ['接收机参数'], 'saved item edits')
        require(layout['widths'] == dict(left=303, right=346) and layout['side'] == 1 and layout['source'] == 4 and
                layout['panes'] == loc['panes'] and (prefs['left_width'], prefs['right_width']) == (303, 346), 'sidebar persistence')
        require(prefs['info'][0]['id'] == 4 and prefs['info'][0]['notes'] ==
                [dict(text='测量 · #4', sample=122760, prn=0)], 'annotation changed after editing or restart')
        record = prefs['info'][0]
        require((record['title'], record['project'], record['memo'], record['starred'], record['hidden']) ==
                ('G04', '独立', '检查早迟差', True, False), 'run details')
        projects = prefs['projects']
        require(sorted(projects['names']) == sorted(['独立', '测量']) and projects['grouped'] and len(projects['links']) == 1 and
                projects['links'][0]['name'] == '测量' and projects['links'][0]['recording'].endswith(str(options[1])), 'recording projects')
    Path(options[1]).unlink()
    report = Path(str(db) + '.html')
    output = root / 'recomputed.html'
    call('recompute-report', report, output)
    require(report.read_bytes() == output.read_bytes(), 'worker report differs from CLI')
    run = 4
    if recording:
        options = [arg for arg in CASES[recording].args()[1:] if arg != '--no-grid']
        run = json.loads(call('run', *options, '--profile'))['id']
    timings = json.loads(call('probe-ui', run, frames))
    require([r['page'] for r in timings] == ['Overview', 'Tracking', 'Acquisition', 'Signal'], timings)
    require(all(r['frames'] == frames and r['p95_ms'] >= r['median_ms'] > 0 for r in timings), timings)
    images = set()
    for i, page in enumerate(('overview', 'signal', 'acquisition', 'surface', 'tracking', 'single', 'navigation',
                              'observations', 'position', 'compare', 'split', 'events', 'input', 'export', 'settings', 'commands',
                              'experiment', 'picker', 'waterfall', 'clock', 'examples', 'drop', 'delete', 'presets',
                               'figure', 'study-figure', 'profile', 'profile-iq', 'grid-split', 'grid-peak', 'notes',
                               'axis', 'expanded', 'menu', 'observation-solo', 'arms', 'sqm', 'prompt',
                                'arms-raw', 'profile-raw', 'prompt-raw', 'overview-rows', 'overview-bars', 'projects', 'record', 'runs')):
        out = root / (page + '.png')
        w, h = (1568, 900) if i % 2 == 0 else (540, 520)
        if page == 'settings':
            w, h = 744, 488
        call('render', out, run, page, w, h, 'en' if i % 2 else 'zh', 'dark' if i % 3 else 'light')
        raw = out.read_bytes()
        require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (w, h), (page, w, h))
        if page == 'overview':
            call('render', out, run, 'input', fail=True)
            require(out.read_bytes() == raw, 'image replaced')
        images.add(hashlib.sha256(raw).digest())
    require(len(images) == 46, 'duplicate pages')
    for page in ('tracking', 'signal', 'observations'):
        out = root / f'{page}-ab.png'
        call('render', out, run, page, 1130, 900, 'en', 'light', 0, '--epoch', 2, '--markers', 2, 0)
        raw = out.read_bytes()
        require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (1130, 900), page)
        images.add(hashlib.sha256(raw).digest())
        call('render', root / f'{page}-invalid.png', run, page, 540, 520, 'zh', 'dark', 0,
             '--epoch', 2, '--markers', 0, 2**64 - 1, fail=True)
    require(len(images) == 49, 'duplicate interval images')
    for width, height, extra in [(540, 520, ()), (1568, 900, ('--changes',))]:
        out = root / f'paired-{width}.png'
        call('render', out, run, 'compare', width, height, 'en', 'light', 0, '--epoch', 2, '--baseline', 2, *extra)
        raw = out.read_bytes()
        require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (width, height), 'paired view')
        images.add(hashlib.sha256(raw).digest())
    require(len(images) == 51, 'duplicate matched views')
    for width, height, lang, theme in [(540, 520, 'en', 'light'), (1568, 900, 'zh', 'dark')]:
        out = root / f'preview-{width}.png'
        call('render', out, 0, 'preview', width, height, lang, theme, 16, '--epoch', 51)
        raw = out.read_bytes()
        require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (width, height), 'simulated preview')
        images.add(hashlib.sha256(raw).digest())
    require(len(images) == 53 and not Path(f'{db}.run--1').exists(), 'preview wrote an archive or reused a page')
    for width, height, lang, theme in [(540, 520, 'en', 'light'), (1568, 900, 'zh', 'dark')]:
        out = root / f'calendar-{width}.png'
        call('render', out, 0, 'calendar', width, height, lang, theme)
        raw = out.read_bytes()
        require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (width, height), 'recording date')
        images.add(hashlib.sha256(raw).digest())
    require(len(images) == 55, 'duplicate calendar views')
    for page in ('settings', 'settings-replay', 'about'):
        for w, h, lang, theme in [(490, 400, 'en', 'light'), (669, 488, 'zh', 'dark'), (670, 488, 'en', 'light')]:
            out = root / f'{page}-{w}.png'
            call('render', out, run, page, w, h, lang, theme)
            raw = out.read_bytes()
            require(raw.startswith(b'\x89PNG') and struct.unpack('>2I', raw[16:24]) == (w, h), (page, w, h))
            images.add(hashlib.sha256(raw).digest())
    require(len(images) == 64, 'duplicate settings views')
    call('render', root / 'bad-calendar.png', run, 'calendar', fail=True)
    call('render', root / 'bad-preview.png', run, 'preview', fail=True)
    require(not (root / 'bad-preview.png').exists(), 'preview accepted a real run id')
    for page, baseline in [('compare', 1), ('compare', 999999), ('tracking', 2)]:
        out = root / f'no-{page}-{baseline}.png'
        call('render', out, run, page, 540, 520, 'en', 'dark', 0, '--epoch', 2, '--baseline', baseline, fail=True)
        require(not out.exists(), 'rendered an invalid comparison')
    with db_session(db) as conn:
        require(conn.execute('select value from preferences where name=?', ('workbench.v1',)).fetchone()[0] == value,
                'UI probe mutated settings')
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'sqlite')
    call('delete', 4)
    call('verify', 2)
    require(not Path(f'{db}.run-4').exists() and report.read_bytes() == output.read_bytes(), 'wrong cleanup scope')
    with db_session(db) as conn:
        stored = dict(conn.execute('select name,value from preferences'))
        after = json.loads(stored['workbench.v1'])
        require(not after['last'] and not after['info'] and all(c['id'] != 4 for c in after['checkpoints']), 'stale notes or cursor')
        require(after['layouts'][0].get('source') is None and after['layouts'][0]['widths'] == layout['widths'], 'deleted layout binding')
        require(not after['zh'] and not after['dark'], 'workspace preference reset')
        require(after['projects'] == projects, 'sibling runs lost their recording project')
        require(json.loads(stored['experiments.v1'])['ids'] == [2], 'stale comparison')
    call('delete', 2)
    with db_session(db) as conn:
        require(not conn.execute("select value from preferences where name='experiments.v1'").fetchall(), 'empty experiment')
    for run_id in (1, 3):
        call('delete', run_id)
    with db_session(db) as conn:
        remaining = json.loads(conn.execute("select value from preferences where name='workbench.v1'").fetchone()[0])
        require(not remaining['projects']['links'] and remaining['projects']['names'] == projects['names'], 'last recording cleanup')
    print(json.dumps(dict(case=recording or 'generated', images=len(images), threads=threads, timings=timings)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/gnsscope-blood')
    parser.add_argument('--recording', choices=CASES)
    parser.add_argument('--frames', type=int, default=48)
    parser.add_argument('--threads', type=int, default=4)
    args = parser.parse_args()
    parent = ROOT / 'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-windows-') as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.frames, args.threads, args.recording)


if __name__ == '__main__':
    main()
