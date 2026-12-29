"""Rune U3 workspace acceptance on private copies of the four-run pre-U3 library.

python3 -B scripts/check-u3-workspace.py --binary PATH \
    --library PATH_TO_FOUR_RUN_FIXTURE --out target/qa/workspace-01
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import sqlite3
import struct
import subprocess
import sys
import time
import traceback
from contextlib import closing
from pathlib import Path

from qa_common import ROOT, checkpointed, digest, four_run_digest, new_output, require, save

HERE = Path(__file__).resolve()
OUTPUT = ROOT / 'target/rc070/round6'
SIZE = (1800, 1100)
PROJECT = 'U3 LabSat'
TITLE = 'Pilot baseline'
NOTE = 'Check CNAV onset'


def identity(binary):
    uuid = subprocess.check_output(['/usr/bin/dwarfdump', '--uuid', binary], text=True).strip()
    require(uuid.startswith('UUID:'), 'Missing Mach-O UUID')
    return dict(path=str(binary), sha256=digest(binary), uuid=uuid, bytes=binary.stat().st_size)


def readonly(path):
    checkpointed(path)
    return closing(sqlite3.connect(path.as_uri() + '?mode=ro&immutable=1', uri=True))


def records(path):
    # Preserve SQLite storage class as well as bytes. Do not round-trip text through JSON.
    with readonly(path) as db:
        names = [d[0] for d in db.execute('SELECT * FROM analysis_runs LIMIT 0').description]
        types = ','.join('typeof("' + n.replace('"', '""') + '")' for n in names)
        db.text_factory = bytes
        result = {}
        for row in db.execute(f'SELECT *,{types} FROM analysis_runs ORDER BY id'):
            cells = result[str(row[names.index('id')])] = {}
            for name, value, kind in zip(names, row, row[len(names):]):
                if kind == b'integer':
                    value = struct.pack('>q', value)
                elif kind == b'real':
                    value = struct.pack('>d', value)
                elif value is None:
                    value = b''
                cells[name] = kind.decode() + ':' + hashlib.sha256(value).hexdigest()
        return result


def unchanged(path, expected):
    actual = records(path)
    require(actual.keys() == expected.keys(), f'{path}: run IDs changed to {list(actual)}')
    for rid, before in expected.items():
        changed = [k for k in before.keys() | actual[rid].keys() if before.get(k) != actual[rid].get(k)]
        require(not changed, f'{path}: run {rid} changed columns {changed}')


def copy_db(source, folder, sha):
    folder.mkdir()
    path = folder / 'runs.sqlite3'
    checkpointed(source)
    shutil.copyfile(source, path)
    require(digest(path) == sha, 'Library copy mismatch')
    return path


def duplicates(path, original, parent):
    # Only used on the experiment copy before its first Rune launch.
    cols = ','.join('"' + k.replace('"', '""') + '"' for k in original[str(parent)] if k != 'id')
    with closing(sqlite3.connect(path)) as db, db:
        for rid in (5, 6):
            db.execute(f'INSERT INTO analysis_runs (id,{cols}) SELECT ?,{cols} FROM analysis_runs WHERE id=?',
                       (rid, parent))
    updated = records(path)
    require(updated.keys() == original.keys() | {'5', '6'} and all(updated[k] == v for k, v in original.items()),
            'Fixture creation changed source rows')
    for rid in ('5', '6'):
        require(all(updated[rid][k] == v for k, v in original[str(parent)].items() if k != 'id'),
                f'Fixture {rid} differs from {parent}')
    return updated


def preference(path, name):
    with readonly(path) as db:
        row = db.execute('SELECT value FROM workbench_preferences WHERE name=?', (name,)).fetchone()
    require(row, f'Missing preference {name}')
    return json.loads(row[0])


def legacy_data(path):
    with readonly(path) as db:
        data = {}
        for rid, outcome, source, settings, snapshot in db.execute(
                'SELECT id,outcome,source,settings,snapshot FROM analysis_runs'):
            cfg = json.loads(settings)
            sig = cfg.get('signal', 'GPS-L1CA')
            require(outcome == 'Complete' and sig == {1:'GPS-L1CA', 2:'GPS-L2CM', 3:'GPS-L2C', 4:'GPS-L2C'}[rid],
                    f'Unexpected record #{rid} {sig} {outcome}')
            run = json.loads(snapshot)
            if rid == 1:
                rate = cfg['sample_rate_hz']//1000
                elapsed = (e['start_sample']//rate for e in run['epochs'])
                times = [f'T + {ms:02} ms' if ms < 1000 else f'T + {ms/1000:.3f} s' for ms in elapsed]
                data[rid] = dict(times=times)
            elif rid == 2:
                samples = [e['sample'] for e in run['cm']['epochs']]
                data[rid] = dict(times=[f'T + {x / cfg["sample_rate_hz"]:.6f} s' for x in samples], samples=samples)
            else:
                directory = Path(json.loads(source)['File']['path']).parent.name
                require(directory == ('zero-input' if rid == 4 else 'recording-input'), f'Wrong input #{rid}')
                epochs = run['l2c']['epochs']
                fixes = [i for i, e in enumerate(epochs) if e['solution'] is not None]
                require(bool(fixes) == (rid == 3), 'Expected fixes only on the real L2C recording')
                seconds = [e['sample']/cfg['sample_rate_hz'] for e in epochs]
                data[rid] = dict(times=[f'{t:.3f} s' for t in seconds], fixes=fixes, seconds=seconds)
            del run
    require(set(data) == {1, 2, 3, 4}, 'Expected four pre-U3 runs')
    session = preference(path, 'analysis_workspace')
    require(session['version'] == 1 and session['run_id'] == 1 and 'tabs' not in session and
            session['location']['left']['page'] == 'Observations' and
            session['location']['cursor'] == len(data[1]['times'])-1, 'Unexpected pre-U3 workspace')
    return data


def wait(key):
    return dict(type='mark', key=key, wait_s=40)


def type_text(value):
    return dict(type='type', text=value, every=.025)


def shot(name):
    return ('capture', name)


def timeline(actions):
    events, points = [], {}
    t = .2
    for item in actions:
        if isinstance(item, tuple):
            require(item[1] not in points, 'Duplicate checkpoint')
            points[item[1]] = round(t, 3)
            t += .14
            continue
        event = dict(type='tap', key=item, wait_s=20) if isinstance(item, str) else dict(item)
        if event.get('type') == 'mark':
            event['name'] = f'ready-{len(events)}'
        events.append(dict(t=round(t, 3), **event))
        t += .45 + len(event.get('text', ''))*event.get('every', 0)
    events.append(dict(t=round(t, 3), type='move', x=4, y=45))
    events.append(dict(t=round(t+.4, 3), close_request=True))
    points['final'] = round(t+.75, 3)
    return events, points


def elements(tree):
    return {e['key']: e for e in tree['elements'] if e.get('key')}


def visible(tree, *keys):
    screen = elements(tree)
    for key in keys:
        require(key in screen, f'Missing {key}')
        e = screen[key]
        x, y, w, h = e['rect']
        require(w > 0 and h > 0 and x >= -.1 and y >= -.1 and x+w <= SIZE[0]+.1 and y+h <= SIZE[1]+.1
                and e.get('opacity', 1) > 0 and e.get('layerOpacity', 1) > 0, f'{key} clipped or hidden {e["rect"]}')
        for ancestor in ('runs-dock', 'configuration-dock', 'experiments-scroll', 'l2c-scroll'):
            if ancestor in e['path'].split('/') and ancestor != key:
                a, b, width, height = screen[ancestor]['rect']
                require(x >= a-.1 and y >= b-.1 and x+w <= a+width+.1 and y+h <= b+height+.1,
                        f'{key} clipped by {ancestor}: {e["rect"]} in {screen[ancestor]["rect"]}')
    return screen


class Case:
    def __init__(self, binary, db, expected, report):
        self.binary, self.db, self.expected, self.report = binary, db, expected, report
        self.stages = report['stages'] = {}

    def capture(self, stage, actions, loads=()):
        folder = self.db.parent / stage
        folder.mkdir()
        print(folder, flush=True)
        events, points = timeline(actions)
        save(folder / 'input.json', events)
        save(folder / 'times.json', points)
        cmd = [str(self.binary), '--size', '%dx%d' % SIZE, '--scale', '1', '--chrome', '--script', 'input.json',
               '--at', str(points['final']), '--tree', 'tree.json', '--snap', 'last.png']
        if len(points) > 1:
            cmd.extend(['--tree-at', ','.join(str(t) for t in list(points.values())[:-1])])
        home = self.db.parent / 'home'
        env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(folder / 'tmp'), LC_ALL='C',
                   XDG_CONFIG_HOME=str(home / 'config'), XDG_DATA_HOME=str(home / 'data'),
                   XDG_CACHE_HOME=str(home / 'cache'), PATH='/usr/bin:/bin', GNSSCOPE_RUNE_LIBRARY=str(self.db),
                   GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1')
        for key in ('HOME', 'TMPDIR', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'):
            Path(env[key]).mkdir(exist_ok=True)
        save(folder / 'command.json', dict(argv=cmd, env=env, cwd=str(folder)))
        audit = self.stages[stage] = dict(points=points, warnings={})
        try:
            with (folder / 'run.log').open('x') as log:
                result = subprocess.run(cmd, cwd=folder, env=env, stdout=log, stderr=log, timeout=300)
                audit['exit_code'] = result.returncode
        finally:
            log = (folder / 'run.log').read_text(errors='replace')
            audit['native'] = [line for line in log.splitlines() if re.search(r'warn|error|overlapping elements', line, re.I)]
            save(folder / 'native.json', audit['native'])
            unchanged(self.db, self.expected)
            audit['unchanged'] = list(self.expected)
        require(result.returncode == 0, f'Rune exited {result.returncode}, see {folder}/run.log')
        trees = {}
        for i, name in enumerate(points):
            file = folder / ('tree.json' if name == 'final' else f'tree.{i}.json')
            tree = trees[name] = json.loads(file.read_text())
            audit['warnings'][name] = tree['warnings']
            require(tree['viewport'] == list(SIZE) and tree['scale'] == 1, f'{stage}/{name} viewport')
        save(folder / 'tree-warnings.json', audit['warnings'])
        require(not any(audit['warnings'].values()), f'{stage}: {audit["warnings"]}')
        require(re.search(r'\b0 overlapping elements\b', log) and not re.search(r'\b[1-9]\d* overlapping elements', log),
                f'{stage}: missing or failed native chrome check')
        png = folder / 'last.png'
        require(png.stat().st_size > 10000, f'{stage}: missing screenshot')
        audit['png_sha256'] = digest(png)
        for rid in loads:
            require(f'stage=replay_load record={rid} result=sqlite' in log, f'{stage}: no SQLite load #{rid}')
        return trees


def active(rid):
    return wait(f'current-run-{rid}')


def saved_views(case, current, cursors):
    root = preference(case.db, 'analysis_workspace')
    require(root.get('run_id') == current, f'Expected saved record {current}, got {root.get("run_id")}')
    require('tabs' not in root and 'active_index' not in root, 'Old tab list persisted')
    views = [*root.get('checkpoints', []), root]
    order = [view['run_id'] for view in views]
    require(sorted(order) == sorted(cursors), f'Wrong saved records {order}')
    for view in views:
        rid, location = view['run_id'], view['location']
        require(location['cursor'] == cursors[rid], f'Run #{rid}: saved cursor {location["cursor"]}')
        if rid == 1:
            require(location['left']['page'] == 'Overview', 'L1 page not saved')
    case.report.setdefault('checkpoints', []).append(dict(active=current, order=order, cursors=cursors))


def check_record(tree, rid, data, index, page='overview'):
    screen = visible(tree, 'signal-heading', 'cursor-time', 'run-status', f'current-run-{rid}')
    require(not any(k.startswith('run-tab') for k in screen), 'Run tabs reappeared')
    selected = [k for k in screen if k.startswith('current-run-')]
    require(selected == [f'current-run-{rid}'], f'Wrong current record {selected}')
    require(screen[selected[0]]['text'] == f'#{rid}' and screen['signal-heading']['text'], 'Missing identity')
    require(screen['run-status']['text'] in ('Replay · Complete', '回放 · 已完成'), 'Not a complete replay')
    expected = data[rid]['times'][index]
    cursor = screen['cursor-time']['text']
    require(cursor == expected, f'Run #{rid}: cursor {cursor!r} expected {expected!r}')
    if rid == 1:
        visible(tree, 'view-overview', 'view-observations')
        require(page in screen and 'cm-diagnostics' not in screen and 'l2c-diagnostics' not in screen,
                f'L1 view missing {page}')
    elif rid == 2:
        visible(tree, 'cm-key', 'first-epoch', 'next-epoch')
        require(screen['cm-key']['text'] == 'GPS-L2CM-G28' and
                screen['cm-sample']['text'] == str(data[rid]['samples'][index]), 'CM diagnostic mismatch')
    else:
        visible(tree, 'l2c-status', 'l2c-last', 'l2c-position', 'l2c-quality')
        fixed = index in data[rid]['fixes']
        require((screen['l2c-status']['text'] in ('Position fix', '已定位')) == fixed, 'L2C fix status mismatch')
        for k in ('position', 'velocity', 'clock', 'quality'):
            require((screen['l2c-'+k]['text'] != '—') == fixed, f'Run #{rid}: stale or missing {k}')


def legacy(case, data):
    trees = case.capture('open', [active(1), wait('observations-history'), shot('old-session'),
                                  'record-4', active(4), wait('l2c-diagnostics'), 'l2c-last'], loads=(1, 4))
    check_record(trees['old-session'], 1, data, len(data[1]['times'])-1, page='observations-history')
    check_record(trees['final'], 4, data, len(data[4]['times'])-1)
    trees = case.capture('restart-zero', [active(4), wait('l2c-diagnostics')], loads=(4,))
    check_record(trees['final'], 4, data, len(data[4]['times'])-1)


def switching(case, data):
    fix = data[3]['fixes'][0]
    cursors = {1: 1, 2: 2, 3: fix}
    trees = case.capture('open-three', [active(1), wait('observations-history'), 'view-overview', wait('overview'),
                          'first-epoch', 'next-epoch', shot('l1'), 'record-2', active(2), wait('cm-diagnostics'),
                          'first-epoch', 'next-epoch', 'next-epoch', shot('cm'), 'record-3', active(3),
                          wait('l2c-diagnostics'), 'l2c-last', dict(type='key', name='Left', shift=True)],
                         loads=(1, 2, 3))
    check_record(trees['l1'], 1, data, 1)
    check_record(trees['cm'], 2, data, 2)
    check_record(trees['final'], 3, data, fix)
    saved_views(case, 3, cursors)

    # Exercise migration from a 0.8.2 workspace with the current record in the middle.
    def store(workspace):
        with closing(sqlite3.connect(case.db)) as db, db:
            db.execute("UPDATE workbench_preferences SET value=? WHERE name='analysis_workspace'",
                       (json.dumps(workspace),))
    old = preference(case.db, 'analysis_workspace')
    old['tabs'] = old.pop('checkpoints')
    old['active_index'] = 1
    store(old)
    trees = case.capture('migrate', [active(3), wait('l2c-diagnostics')], loads=(3,))
    check_record(trees['final'], 3, data, fix)
    log = (case.db.parent / 'migrate' / 'run.log').read_text()
    require(re.findall(r'stage=replay_load record=(\d+)', log) == ['3'], 'Startup loaded inactive records')
    saved_views(case, 3, cursors)

    # No seek or view button after reopening. Verify each restored view before the next switch.
    trees = case.capture('restore-three', [active(3), wait('l2c-diagnostics'), shot('l2c'),
                          'record-1', active(1), wait('overview'), shot('l1'),
                          'record-2', active(2), wait('cm-diagnostics')], loads=(3, 1, 2))
    for name, rid in [('l2c', 3), ('l1', 1), ('final', 2)]:
        check_record(trees[name], rid, data, cursors[rid])
    saved_views(case, 2, cursors)
    trees = case.capture('draft', [active(2), wait('cm-diagnostics'), 'new-analysis', wait('start-analysis'),
                         shot('draft'), 'record-3', active(3), wait('l2c-diagnostics')], loads=(2, 3))
    require(not any(k.startswith('current-run-') for k in elements(trees['draft'])), 'Draft carries a stale ID')
    check_record(trees['final'], 3, data, fix)
    saved_views(case, 3, cursors)
    # Respect an intentionally empty workspace written by a previous build.
    store(dict(version=1, closed=True))
    trees = case.capture('restart-closed', [wait('overview'), wait('record-3')])
    screen = visible(trees['final'], 'new-analysis', 'source-type', 'run-status', 'overview')
    require(screen['source-type']['text'] in ('SIMULATED', '模拟数据') and
            screen['run-status']['text'] in ('Preview', '预览'), 'Expected the simulated preview')
    require(not any(k.startswith(('current-run-', 'run-tab')) for k in screen) and
            'l2c-diagnostics' not in screen, 'Unexpected record in preview')
    require(preference(case.db, 'analysis_workspace').get('closed') is True, 'Lost closed marker on restart')


def check_catalog(case):
    with readonly(case.db) as db:
        projects = db.execute('SELECT id,name FROM library_projects').fetchall()
        assignments = db.execute('SELECT run_id,project_id FROM run_project_overrides').fetchall()
        details = db.execute('SELECT run_id,name,note,favorite FROM run_details').fetchall()
    require(projects == [(1, PROJECT)] and assignments == [(3, 1)] and details == [(3, TITLE, NOTE, 1)],
            f'Unexpected saved project metadata: {projects}, {assignments}, {details}')
    case.report['catalog'] = dict(projects=projects, assignments=assignments, details=details)


def check_history(tree, ids):
    screen = elements(tree)
    actual = {int(k[7:]) for k in screen if re.fullmatch(r'record-\d+', k)}
    require(actual == set(ids), f'Expected history {ids}, saw {actual}')
    require(not {'project-warning', 'project-error', 'projects-reload'} & screen.keys(), 'Project error displayed')
    if 3 in ids:
        hint = screen['record-3'].get('help', '')
        require(TITLE in hint and NOTE in hint, f'Name or note missing from run tooltip {hint!r}')
        require(screen['run-starred-3']['help'] in ('Favorite', '已收藏'), 'Favorite not set')


def projects(case, data):
    trees = case.capture('create', [active(1), wait('observations-history'), wait('archive-filters'), shot('before'),
                         'archive-filters', wait('project-new'),
                         'project-new', wait('config-project-name'), 'config-project-name', type_text(PROJECT),
                         'project-save', wait('project-saved'), 'archive-filters', wait('project-select-1')], loads=(1,))
    visible(trees['before'], 'new-analysis', 'archive-find', 'archive-filters')
    require(not {'archive-search', 'project-new', 'project-switch', 'project-clear', 'archive-favorites'}
            & elements(trees['before']).keys(), 'Expanded tools on startup')
    screen = visible(trees['final'], 'project-select-1', 'project-rename-1')
    require(screen['project-select-1']['help'] == PROJECT, 'New project not visible')
    trees = case.capture('edit', [active(1), wait('run-more-3'), 'run-more-3', 'run-edit-3', wait('config-run-note'),
                         'config-project-name', type_text(TITLE), 'config-run-note', type_text(NOTE),
                         'project-destination', wait('project-target-1'), 'project-target-1', shot('form'),
                         'project-save', wait('project-saved'), 'run-more-3', 'run-favorite-3', shot('all'),
                         'archive-filters', 'archive-favorites'], loads=(1,))
    visible(trees['form'], 'config-project-name', 'config-run-note', 'project-destination', 'project-save')
    check_history(trees['all'], [1, 2, 3, 4])
    check_history(trees['final'], [3])
    check_catalog(case)

    # Filters are transient. Reapply each independently after loading the saved catalog.
    trees = case.capture('restart', [active(1), wait('run-more-3'), shot('all'), 'archive-filters', 'archive-favorites',
                         dict(type='move', key='record-3'), shot('favorite'), 'archive-clear-filters',
                         'archive-filters', wait('project-select-1'), 'project-select-1', dict(type='move', key='record-3'),
                         shot('scope'), 'record-3', active(3), wait('l2c-diagnostics'),
                         'l2c-last'], loads=(1, 3))
    check_history(trees['all'], [1, 2, 3, 4])
    require(elements(trees['all'])['run-more-3']['opacity'] == 0, 'Idle row shows its action menu')
    for point in ('favorite', 'scope'):
        visible(trees[point], 'record-3', 'run-more-3', 'run-starred-3')
        check_history(trees[point], [3])
    require(elements(trees['scope'])['project-clear']['help'].endswith(PROJECT), 'Wrong project scope')
    check_record(trees['final'], 3, data, len(data[3]['times'])-1)
    require(elements(trees['final'])['signal-heading']['text'] == TITLE, 'Run title missing from header')
    check_catalog(case)


def check_experiments(case, tree, expected):
    saved = preference(case.db, 'experiments.v1')
    require(saved['ids'] == [3, 5, 6] and saved['base'] == 5 and saved['window'] == [50, 80]
            and saved['gps'] is False and saved.get('prn') is None, f'Wrong comparison preferences {saved}')
    s = visible(tree, 'experiments-toggle', 'experiments-start', 'experiments-end', 'experiments-apply',
                'experiments-elapsed', *(f'experiments-base-{rid}' for rid in saved['ids']))
    selected = {k for k in s if re.fullmatch(r'experiments-remove-\d+', k)}
    require(selected == {f'experiments-remove-{rid}' for rid in saved['ids']}, f'Wrong selected runs {selected}')
    require('experiments-retry' not in s and 'experiments-run-2' not in s, 'Comparison error or CM admitted')
    labels = [' '.join(e['text'].split()) for e in tree['elements'] if e.get('text')]
    require('Relative to baseline only' in labels or '仅相对基线' in labels, 'Missing relative-only indication')
    require(any(label.endswith('50.000000 – 80.000000 s') for label in labels), 'Displayed interval mismatch')
    require(labels.count('Δ #5') == 2, 'Wrong baseline for comparison rows')

    def cells(key):
        path = s[key]['path'] + '/'
        return [e for e in tree['elements'] if e['path'].startswith(path) and e.get('text')]

    def right(cell):
        x, _, width, _ = cell['rect']
        return x + width

    for rid in saved['ids']:
        header = cells(f'experiments-columns-{rid}')
        require(len(header) == (2 if rid == 5 else 3) and (rid == 5 or header[-1]['text'] == 'Δ #5'),
                f'Wrong columns for run {rid}')
        for k in range(17):
            key = f'experiments-stat-{rid}-{k}'
            row = cells(key)
            require(abs(s[key]['rect'][1] - s[f'experiments-stat-5-{k}']['rect'][1]) < 1,
                    f'Run {rid} and baseline disagree on row height at {k}')
            require(len(row) == len(header) and all(abs(right(a) - right(b)) < 1
                    for a, b in zip(header[1:], row[1:])), f'Misaligned statistics for run {rid}, row {k}')
    paired = [label for label in labels if label.startswith(('Paired fixes ', '配对定位 '))]
    require(len(paired) == 3 and all(label.endswith(f'{expected}/{expected} · 100.0%') for label in paired),
            f'Unexpected paired fixes {paired}, expected {expected} per run')
    require(sum(label in ('Identical settings', '参数一致') for label in labels) == 2,
            'Same-recording fixtures should have identical settings')
    return saved


def experiments(case, data):
    expected = sum(50 <= data[3]['seconds'][i] <= 80 for i in data[3]['fixes'])
    require(expected > 0, 'Experiment window lacks fixes')
    case.report['expected_paired_fixes_per_run'] = expected
    enter = [active(1), wait('observations-history'), 'experiments-toggle', wait('experiments-search')]
    # Only the completed asynchronous report mounts the channel metrics controls.
    ready = wait('experiments-prn-0')
    trees = case.capture('compare', [*enter, shot('choices'), 'experiments-run-3', 'experiments-run-5',
                         'experiments-run-6', ready, 'experiments-base-5', ready, 'experiments-elapsed',
                         'experiments-start', type_text('50'), 'experiments-end', type_text('80'),
                         'experiments-apply', ready], loads=(1,))
    visible(trees['choices'], 'experiments-run-3', 'experiments-run-5', 'experiments-run-6')
    first = check_experiments(case, trees['final'], expected)
    case.report['selected'] = first
    # Use the actual panel geometry from the first launch to photograph the restored trajectory.
    screen = elements(trees['final'])
    x, y, w, h = screen['experiments-scroll']['rect']
    plot = screen['experiments-plot-9']['rect']
    scroll = dict(type='scroll', x=x+w/2, y=y+h/2, dy=y+h/2-plot[1]-plot[3]/2)
    trees = case.capture('restore-comparison', [*enter, ready, shot('restored'), scroll], loads=(1,))
    restored = check_experiments(case, trees['restored'], expected)
    visible(trees['final'], 'experiments-plot-9')
    require(first == restored, 'Comparison preferences changed during restart')
    case.report['restored'] = restored


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ('binary', 'library', 'out'):
        parser.add_argument('--'+flag, type=Path, required=True)
    args = parser.parse_args()
    binary, source = args.binary.resolve(strict=True), args.library.resolve(strict=True)
    require(sys.platform == 'darwin' and binary.is_file() and os.access(binary, os.X_OK), 'Need macOS Rune binary')
    source_sha = four_run_digest(source)
    out = new_output(args.out, OUTPUT)
    report = dict(passed=False, started=time.time(), argv=sys.argv, python=sys.version, script_sha256=digest(HERE),
                  library=str(source), source_sha256=source_sha, cases={}, failures={})
    try:
        report['binary'] = identity(binary)
        original = report['original'] = records(source)
        data = legacy_data(source)
        report['epoch_counts'] = {k: len(v['times']) for k, v in data.items()}
        for name, test in [('legacy', legacy), ('projects', projects), ('switching', switching), ('experiments', experiments)]:
            audit = report['cases'][name] = dict(passed=False)
            try:
                db = copy_db(source, out / name, report['source_sha256'])
                expected = original
                if name == 'experiments':
                    expected = duplicates(db, original, 3)
                    audit['fixture'] = dict(copied_from=3, duplicate_ids=[5, 6], independent_recordings=1,
                                            description='Exact SQLite copies except ID. No independent receiver reruns.',
                                            inserted={i: expected[i] for i in ('5', '6')})
                    save(db.parent / 'fixture.json', audit['fixture'])
                case = Case(binary, db, expected, audit)
                test(case, data)
                unchanged(db, expected)
                audit['passed'] = True
            except Exception:
                report['failures'][name] = traceback.format_exc()
                print(report['failures'][name], file=sys.stderr)
        require(not report['failures'], f'Failed cases: {list(report["failures"])}')
        report['passed'] = True
    except Exception:
        report['error'] = traceback.format_exc()
        raise
    finally:
        try:
            checkpointed(source)
            report['source_sha256_after'] = digest(source)
            require(report['source_sha256_after'] == report['source_sha256'], 'Source library changed')
            if 'binary' in report:
                report['binary_after'] = identity(binary)
                require(report['binary_after'] == report['binary'], 'Binary changed during test')
        except Exception:
            report.update(passed=False, integrity_error=traceback.format_exc())
            raise
        finally:
            report['finished'] = time.time()
            save(out / 'summary.json', report)
            print(out / 'summary.json', flush=True)


if __name__ == '__main__':
    main()
