#!/usr/bin/env python3
"""Open a checkpointed L5 fixture with the previous and candidate desktops on one private copy."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import runpy
import shutil
import sqlite3
import subprocess
import sys

from qa_common import digest, fresh_directory, legacy_update_controls, require, resolve_version, save

HERE = Path(__file__).resolve()
qa = runpy.run_path(str(HERE.with_name('check-u3-workspace.py')))
readonly = qa['readonly']


def archives(path):
    return {str(f.relative_to(path.parent)): digest(f)
            for d in path.parent.glob(path.name + '.l5-*') for f in d.rglob('*') if f.is_file()}


def state(path):
    with readonly(path) as db:
        require(db.execute('PRAGMA integrity_check').fetchall() == [('ok',)], 'SQLite integrity check')
        require(not db.execute('PRAGMA foreign_key_check').fetchall(), 'SQLite foreign keys')
        bindings = db.execute('SELECT * FROM l5_run_archives ORDER BY run_id').fetchall()
        prefs = dict(db.execute('SELECT name,value FROM workbench_preferences'))
    return bindings, prefs


def capture(binary, db, name, *actions, settings=False):
    folder = db.parent / name
    folder.mkdir()
    events, points = qa['timeline'](actions)
    save(folder / 'input.json', events)
    cmd = [binary, '--scale', '1', '--size', '548x608' if settings else '1568x900',
           '--script', 'input.json', '--at', str(points['final']), '--tree', 'tree.json', '--settle']
    if settings:
        cmd.extend(['--window', 'settings'])
    if sys.platform == 'darwin':
        cmd.append('--chrome')
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0')
    with (folder / 'run.log').open('xb') as log:
        subprocess.run(cmd, env=env, cwd=folder, stdout=log, stderr=log, timeout=120, check=True)
    data = json.loads((folder / 'tree.json').read_bytes())
    require(not data['warnings'], f'{name} tree warnings')
    return {e['key']: e for e in data['elements'] if e.get('key')}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ('previous', 'binary', 'library', 'out'):
        parser.add_argument('--' + flag, required=True, type=Path)
    parser.add_argument('--expect-version', help='Expected candidate version, defaults to the desktop manifest')
    args = parser.parse_args()
    old, new, source = (p.resolve(strict=True) for p in (args.previous, args.binary, args.library))
    version, _ = resolve_version(args.expect_version)
    original = qa['records'](source)
    files = archives(source)
    require(files and original, 'Expected a closed test library with L5 sidecars and L5 selected')
    sha = digest(source)
    out = fresh_directory(args.out)
    db = out / source.name
    shutil.copyfile(source, db)
    require(digest(db) == sha, 'Library copy mismatch')
    for directory in source.parent.glob(source.name + '.l5-*'):
        shutil.copytree(directory, out / directory.name)
    # Simulate a preserved queue without starting a receiver or accessing IQ.
    with closing(sqlite3.connect(db)) as conn, conn:
        pending = [[json.loads(s), json.loads(c)] for s, c in conn.execute(
            "SELECT source,settings FROM analysis_runs WHERE outcome='Complete' ORDER BY id LIMIT 2")]
        conn.execute('INSERT OR REPLACE INTO workbench_preferences VALUES (?,?)', ('pending', json.dumps(pending)))
    previous = capture(old, db, 'previous-settings', 'language-zh', settings=True)
    appearance = ['settings-appearance'] if 'settings-appearance' in previous else []
    capture(old, db, 'previous-theme', *appearance, 'scheme-light', 'accent-rose', settings=True)
    ready = qa['wait']('l5-duration')
    last = capture(old, db, 'previous-last', ready, 'l2c-last')
    before = capture(old, db, 'previous', ready, 'l2c-first', 'l2c-next')
    require(before['receiver-status']['text'].startswith('历元 2 / ') and
            before['cursor-time']['text'] != last['cursor-time']['text'], 'Need a non-default replay position')
    bindings, prefs = state(db)
    expected = json.loads(prefs['interface'])
    require(expected['language'] == 'zh-Hans' and expected['scheme'] == 'Light' and expected['accent'] == 'Rose',
            'Previous build did not save the fixture preferences')
    run = json.loads(prefs['analysis_workspace'])['run_id']
    require(f'run-tab-active-{run}' in before or f'current-run-{run}' in before, 'Previous selection missing')
    keys = ['receiver-status', 'cursor-time', 'l5-duration', 'l5-timeline', 'l2c-status',
            *(f'queue-open-{i}' for i in range(len(pending)))]
    if 'l5-v01-notice' in before:
        keys.append('l5-v01-notice')
    # Pre-policy runs and queued L5 jobs must now explicitly identify Strict.
    strict = '严格模式 · 要求 MT10 第 54 位指示 L5 健康。'
    labels = {key: before[key].get('label') for key in keys}
    for i, (_, cfg) in enumerate(pending):
        if cfg.get('signal') == 'GPS-L5' and 'l5-result-policy' not in before:
            key = f'queue-open-{i}'
            require(labels[key].endswith(' · GPS-L5'), 'Unexpected legacy L5 job')
            labels[key] += ' · ' + strict
    for name, enabled in [('candidate', True), ('restart', False)]:
        view = capture(new, db, name, ready)
        require(view[f'current-run-{run}']['text'] == f'#{run}', f'{name} changed selection')
        require(not any(k.startswith('run-tab') for k in view), f'{name} restored old tabs')
        require(view['l5-result-policy']['text'] == strict, f'{name} changed legacy L5 health policy')
        for key in keys:
            require(view[key].get('text') == before[key].get('text') and
                    view[key].get('label') == labels[key], f'{name} changed {key}')
        about = capture(new, db, name + '-about', 'settings-updates', 'pref-auto-update', 'settings-about', settings=True)
        require(about['about-version']['text'].startswith('v' + version + '  ·  '), 'Unexpected candidate build')
        require(about['settings-heading']['label'] == '关于 GNSScope' and
                about['settings-window']['fill'] == '#f2f2f4ff', 'Language or theme changed')
        actual, values = state(db)
        require(bindings == actual, 'Archive bindings changed')
        updated = dict(expected, auto_update=enabled, auto_install=False, update_route='GitHub')
        if not legacy_update_controls(version):
            del updated['auto_install']
        require(json.loads(values['interface']) == updated, 'Preference mismatch')
        for key in ('pending', 'experiments.v1'):
            require(values.get(key) == prefs.get(key), f'{key} changed')
        workspace = json.loads(prefs['analysis_workspace'])
        if 'tabs' in workspace:
            workspace['checkpoints'] = workspace.pop('tabs')
            workspace.pop('active_index', None)
        require(json.loads(values['analysis_workspace']) == workspace, 'Saved analysis changed')
        qa['unchanged'](db, original)
        require(archives(db) == files, 'L5 archive files changed')
    end = capture(new, db, 'candidate-last', ready, 'l2c-last')
    for key in ('receiver-status', 'cursor-time', 'l2c-status'):
        require(end[key]['text'] == last[key]['text'], f'Last epoch changed {key}')
    qa['unchanged'](db, original)
    require(archives(db) == files, 'Seeking modified a sidecar')
    qa['checkpointed'](source)
    require(digest(source) == sha and archives(source) == files, 'Source fixture changed')
    save(out / 'summary.json', dict(previous=digest(old), candidate=digest(new), version=version,
         source=sha, records=original, sidecars=files, queued=len(pending), active=run,
         restored=before['receiver-status']['text'], epoch=end['receiver-status']['text'], passed=True))
    print(out / 'summary.json')


if __name__ == '__main__':
    main()
