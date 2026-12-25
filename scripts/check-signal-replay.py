"""macOS Rune signal replay regression. Use --legacy-only for the round-one binary.

python3 -B scripts/check-signal-replay.py --binary PATH --out target/rc070/round3/dev-interaction/NEW
The full check returns from CM record 2 to L1 and verifies both the default and signal-keyed exports.
"""

import argparse
import csv
import hashlib
import json
import math
import os
import shutil
import sqlite3
import subprocess
import sys
from contextlib import closing
from itertools import zip_longest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'target/rc070/round3/dev-interaction'
DEMO = ROOT / 'target/rc060/v05/seed.sqlite3'
L1 = ROOT / 'target/rc060/pass6/l1.sqlite3'
BASE = ROOT / 'target/rc070/final/replay/export-candidate/observations.csv'
CM = ROOT / 'target/rc070/signals/CM_28.csv'
IQ = ROOT / 'data/labsat4/File_L2C.dat'
FIXTURES = {
    DEMO: '6265e1088be1ec997a833e3ecb3fb02408ef5972179597247aeebd24e08fa0ba',
    L1: '09b4ff2b0870849c4e9d3abf18d90596442382d3b6ed71c33b4f9422e6629ed8',
    BASE: 'b661eac81ac2aa952b8469e3631f34b9b5600dd58a406a922b41e5896927c7ef',
    CM: '68088ec6faa6484009ef1620b15820c96b8cb16e9f6d996512e9a9a109a5434e',
    IQ: 'bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c',
    IQ.with_suffix('.ini'): 'a926d90a285af043cfd21c0cebe14cd5a660d0de309fe9ae9c016c5ecdb6be81',
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(4 << 20), b''):
            sha.update(block)
    return sha.hexdigest()


def save(path, data):
    with path.open('x', encoding='utf-8') as f:
        json.dump(data, f, indent=2, ensure_ascii=False, allow_nan=False)
        f.write('\n')


def checkpointed(path):
    for suffix in ('-wal', '-journal'):
        sidecar = Path(str(path) + suffix)
        require(not sidecar.exists() or not sidecar.stat().st_size, f'Uncheckpointed {sidecar}')


def records(path):
    checkpointed(path)
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro&immutable=1', uri=True)) as db:
        return db.execute('''SELECT id, outcome, source, samples, message, CAST(settings AS BLOB),
                             CAST(snapshot AS BLOB) FROM analysis_runs ORDER BY id''').fetchall()


def fingerprint(row):
    return {key: hashlib.sha256(value).hexdigest()
            for key, value in zip(('settings_sha256', 'snapshot_sha256'), row[-2:])}


def tap(t, key):
    return dict(t=t, type='tap', key=key, wait_s=15)


def launch(binary, db, stage, events, expected, audit, export_key=None, record_id=1, *, wait_for_selection=False):
    folder = db.parent / stage
    folder.mkdir()
    script, tree, png, log, output = (folder / name for name in
                                      ('input.json', 'run.tree.json', 'run.png', 'run.log', 'observations.csv'))
    # History rows and the preview timeline can exist while SQLite is still loading.
    # Gate the next action on a control belonging to the requested recording.
    target = {1: 'timeline-annotations' if json.loads(expected[0][2]) == 'Demo' else 'jump-TRIAL-FAILED',
              2: 'cm-diagnostics'}[record_id]
    selected = next(e for e in events if e.get('key') == f'record-{record_id}' and e.get('type') == 'tap')
    if wait_for_selection:
        # A grouped library may push the event landmarks out of the viewport.
        target = {1: 'timeline-annotations', 2: 'cm-diagnostics'}[record_id]
        events = [*events, dict(t=selected['t'] + .12, type='mark', name='active',
                                key=f'replay-view-{record_id}', wait_s=20)]
    events = [*events, dict(t=selected['t'] + .18, type='mark', name='loaded', key=target, wait_s=20)]
    events.sort(key=lambda e: e['t'])
    if export_key:
        t = events[-1]['t'] + .55
        events.extend([tap(t, export_key), {'t': t + .35, 'type': 'file-dialog', 'path': str(output)}])
    save(script, events)
    home = db.parent / 'home'
    env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(folder / 'tmp'),
               XDG_CONFIG_HOME=str(home / 'config'), XDG_DATA_HOME=str(home / 'data'),
               XDG_CACHE_HOME=str(home / 'cache'), GNSSCOPE_RUNE_LIBRARY=str(db),
               GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', LC_ALL='C', PATH='/usr/bin:/bin')
    for name in ('HOME', 'TMPDIR', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'):
        Path(env[name]).mkdir(exist_ok=True)
    cmd = [str(binary), '--size', '1568x900', '--scale', '1', '--chrome', '--at',
           str(events[-1]['t'] + .95), '--script', str(script), '--tree', str(tree), '--snap', str(png)]
    save(folder / 'command.json', dict(argv=cmd, env=env, cwd=str(folder)))
    print(folder, flush=True)
    with log.open('x') as f:
        result = subprocess.run(cmd, cwd=folder, env=env, stdout=f, stderr=f, timeout=480)
    rows = records(db)
    require(rows[:len(expected)] == expected, f'{stage}: saved settings, snapshot or metadata changed')
    if stage == 'process-cm' and len(rows) == 2:
        settings = json.loads(rows[1][-2] or '{}')
        audit[stage] = dict(outcome=rows[1][1], message=rows[1][4], unchanged_records=[1],
                            settings={k: settings.get(k) for k in ('signal', 'prn', 'sample_rate_hz', 'duration_ms')})
        require(rows[1][1] == 'Complete', f'Record 2: {rows[1][1]}: {rows[1][4]}')
    require(result.returncode == 0, f'{stage}: Rune exited {result.returncode}, see {log}')
    require(len(rows) == len(expected) + int(stage == 'process-cm'), f'{stage}: unexpected run count')
    view = json.loads(tree.read_text())
    require(not view['warnings'] and view['viewport'] == [1568, 900] and view['scale'] == 1,
            f'{stage}: tree warnings or geometry: {view["warnings"]}')
    require(png.stat().st_size > 10000, f'{stage}: missing screenshot')
    labels = {e['key']: e.get('text') for e in view['elements'] if e.get('key')}
    status, cursor = labels.get('run-status'), labels.get('cursor-time')
    require(status in ('Replay · Complete', '回放 · 已完成'), f'{stage}: status {status!r}')
    require(f'record-{record_id}' in labels, f'{stage}: missing record {record_id}')
    if record_id == 2:
        require('cm-diagnostics' in labels and 'view-observations' not in labels and
                labels.get('cm-key') == 'GPS-L2CM-G28' and 'G28' in labels.get('cm-identity', '') and
                'No CL, CNAV, pseudoranges or PVT' in labels.get('cm-limits', ''),
                f'{stage}: wrong CM identity or missing preview limitations')
    if export_key:
        require(output.is_file(), f'{stage}: export did not create a CSV')
        require(f'stage=replay_load record={record_id} result=sqlite' in log.read_text(),
                f'{stage}: missing SQLite reload evidence')
    audit.setdefault(stage, {}).update(status=status, cursor=cursor, unchanged_records=[r[0] for r in expected],
                                       export_key=export_key, csv_sha256=digest(output) if export_key else None)
    return cursor, output, rows, labels


def csv_rows(path):
    with path.open(encoding='utf-8-sig', newline='') as f:
        reader = csv.DictReader(f, strict=True)
        require(reader.fieldnames and len(set(reader.fieldnames)) == len(reader.fieldnames),
                f'{path}: missing or duplicate headers')
        for row in reader:
            require(None not in row and None not in row.values(), f'{path}:{reader.line_num}: row width')
            yield row


def check_legacy_csv(path, epochs, rate, demo, *, keyed=False):
    if not demo and not keyed:
        require(path.read_bytes() == BASE.read_bytes(), f'{path}: default L1 CSV differs from first-round bytes')
    reference = csv_rows(BASE)
    baseline = next(reference)
    extra = ['signal', 'signal_key'] if keyed else []
    expected = ((e['start_sample'], f'G{sat["prn"]:02}') for e in epochs for sat in e['telemetry']['satellites'])
    count = g28 = used = 0
    for count, (row, identity) in enumerate(zip_longest(csv_rows(path), expected), 1):
        require(row and identity, f'{path}: unexpected row count at {count}')
        sample, prn = identity
        if count == 1:
            require(list(row) == list(baseline) + extra, f'{path}: unexpected CSV columns {list(row)}')
        if keyed:
            require((row['signal'], row['signal_key']) == ('GPS-L1CA', f'GPS-L1CA-{prn}'),
                    f'{path}:{count}: wrong signal or signal_key for {prn}')
        require((row['prn'], row['sample_index'], row['elapsed_ms'], row['source']) ==
                (prn, str(sample), str(sample // rate), 'simulated' if demo else 'recording'),
                f'{path}:{count}: identity or time mismatch')
        if not demo:
            if count > 1:
                baseline = next(reference, None)
            require(baseline, f'First-round CSV shorter at row {count}')
            changed = [k for k, v in baseline.items() if row[k] != v]
            require(not changed, f'{path}:{count}: changed fields {changed}')
        if prn == 'G28':
            g28 += 1
            used += int(row['used'] == '1' and bool(row['pseudorange_m']))
    if not demo:
        require(next(reference, None) is None and (count, g28) == (43072, 1346) and used > 0,
                f'L1 rows={count}, G28={g28}, used={used}')
    require(count > 0, 'Empty CSV')
    return dict(rows=count, g28=g28, g28_used=used, signal_columns=extra,
                compared_fields=len(baseline) if not demo else 0)


def legacy(binary, out, seed, report):
    demo = seed == DEMO
    name = 'v05' if demo else 'v06'
    folder = out / name
    folder.mkdir()
    db = folder / 'runs.sqlite3'
    checkpointed(seed)
    shutil.copyfile(seed, db)
    require(digest(db) == FIXTURES[seed], f'{seed}: copy mismatch')
    original = records(db)
    row, = original
    require(row[:2] == (1, 'Complete'), f'{seed}: unexpected run')
    epochs = json.loads(row[-1])['epochs']
    rate = json.loads(row[-2])['sample_rate_hz'] // 1000
    require((len(epochs), rate) == ((120, 4000) if demo else (1346, 10230)), f'{seed}: wrong fixture')
    audit = report[name] = dict(epochs=len(epochs), **fingerprint(row))
    endpoint = f'T + {epochs[-1]["start_sample"] // rate / 1000:.3f} s'
    for stage in ('open', 'restart'):
        events = [tap(.25, 'record-1'), tap(.8, 'last-epoch'), tap(1.35, 'view-observations')]
        cursor, path, _, _ = launch(binary, db, stage, events, original, audit, export_key='export')
        require(cursor == endpoint, f'{stage}: {cursor!r} != {endpoint!r}')
        audit[stage].update(check_legacy_csv(path, epochs, rate, demo))
    require(audit['open']['csv_sha256'] == audit['restart']['csv_sha256'], f'{name}: restart changed export')
    audit['passed'] = True
    return db, original


def cm_snapshot(row):
    require(row[:2] == (2, 'Complete') and row[3] == 1121845248, 'Incomplete CM recording')
    # A linked worktree can reach the original recording through a different path.
    source = json.loads(row[2])
    recorded = Path(source['File']['path'])
    require(source == {'File': {'path': str(recorded), 'format': 'Int8'}} and recorded.samefile(IQ),
            'Wrong CM source')
    settings, run = map(json.loads, row[-2:])
    require((settings['signal'], settings['prn'], settings['sample_rate_hz'], settings['intermediate_frequency_hz'])
            == ('GPS-L2CM', 28, 10230000, 0), 'Wrong CM settings')
    require(run['samples'] == row[3] and run['epochs'] == [] and run['detection'] is None,
            'Unexpected L1 telemetry in CM run')
    cm = run['cm']
    require((cm['signal'], cm['prn'], cm['state']) == ('GPS-L2CM', 28, 'Locked'), 'Wrong CM identity/state')
    require(cm['epoch_count'] == len(cm['epochs']) == 5482 and cm['locked_epochs'] == 5480
            and cm['event_count'] == len(cm['events']) == 2 and cm['losses'] == cm['trial_failures'] == 0,
            'Incomplete or interrupted CM preview')
    require([e['kind'] for e in cm['events']] == ['Acquired', 'Locked'], 'Unexpected CM event sequence')
    require(409200 == cm['events'][0]['decision_sample_exclusive'] < cm['events'][1]['decision_sample_exclusive']
            <= row[3], 'Invalid decision time')
    return cm


def compare_s1(epochs):
    reference = list(csv_rows(CM))
    require(len(reference) == len(epochs) == 5482, 'Wrong S1 or CM epoch count')
    max_sample = max_hz = locked = 0
    for index, (row, ref) in enumerate(zip(epochs, reference)):
        sample = int(row['sample'])
        require(sample // 204600 == index == int(ref['block']), f'CM epoch {index}: incorrect absolute time')
        require(row['state'] == ('PullIn' if index < 2 else 'Locked'), f'CM epoch {index}: unexpected state')
        # Same bounds as gnss-core/tests/l2cm_real.rs for the independently tracked interval.
        if row['state'] == 'Locked':
            locked += 1
            samples = abs(sample - int(ref['sample']))
            delta = abs(float(row['doppler_hz']) - float(ref['estimate_hz']))
            require(samples <= 1 and delta < 2.5, f'CM epoch {index}: S1 difference {samples} samples, {delta} Hz')
            max_sample, max_hz = max(max_sample, samples), max(max_hz, delta)
    return dict(locked_compared=locked, max_sample_error=max_sample, max_doppler_error_hz=max_hz)


def check_cm_csv(path, cm):
    # The CM export is a diagnostics table. Reject observation/PVT fields, including blank ones.
    columns = set('signal_key signal prn row index sample decision_sample_exclusive state event delay_samples '
                  'doppler_hz ratio ratio_kind coherence phase_error_rad'.split())
    rows = csv_rows(path)
    epochs = []
    for kind in ('epoch', 'event'):
        for index, saved in enumerate(cm[kind + 's']):
            row = next(rows, None)
            where = f'{path}: {kind} {index}'
            require(row and row.keys() == columns, f'{where}: missing row or unexpected schema')
            require((row['signal_key'], row['signal'], row['prn'], row['row'], row['index']) ==
                    ('GPS-L2CM-G28', 'GPS-L2CM', 'G28', kind, str(index)), f'{where}: wrong identity')
            sample = int(row['sample'])
            require(sample == saved['sample'] and sample % 204600 == int(row['delay_samples']) == saved['delay_samples'],
                    f'{where}: wrong sample or code delay')
            for key in ('doppler_hz', 'ratio', 'coherence', 'phase_error_rad'):
                if key in saved:
                    require(math.isfinite(float(row[key])) and abs(float(row[key]) - saved[key]) < 1e-8,
                            f'{where}: {key} differs from snapshot')
                else:
                    require(not row[key], f'{where}: unexpected {key}')
            if kind == 'event':
                require(row['event'] == saved['kind'] and not row['state'] and
                        sample < int(row['decision_sample_exclusive']) == saved['decision_sample_exclusive'] and
                        row['ratio_kind'] == ('peak_mean' if index == 0 else 'prompt'), f'{where}: decision')
                continue
            require(row['state'] == saved['state'] and
                    not row['decision_sample_exclusive'] and not row['event'] and row['ratio_kind'] == 'prompt',
                    f'{where}: epoch semantics')
            epochs.append(row)
    require(next(rows, None) is None, 'Extra CM rows')
    return dict(epochs=len(epochs), events=len(cm['events']), pvt=False, **compare_s1(epochs))


def check_cm(binary, db, original, report):
    audit = report['cm'] = dict(signal_key='GPS-L2CM-G28')
    events = [tap(.25, 'new-analysis'), dict(t=.85, drop_files=dict(paths=[str(IQ)], at=[760, 380])),
              tap(1.35, 'l2c-cm-diagnostic'), tap(1.85, 'start-analysis'),
              dict(t=2.4, type='move', key='record-2', wait_s=420),
              tap(3, 'record-2')]
    _, _, saved, _ = launch(binary, db, 'process-cm', events, original, audit, record_id=2, wait_for_selection=True)
    cm = cm_snapshot(saved[1])
    audit.update(fingerprint(saved[1]))
    cursor, path, _, labels = launch(binary, db, 'restart-cm', [tap(.25, 'record-2'), tap(.8, 'last-epoch')],
                                     saved, audit, export_key='cm-export', record_id=2)
    first, last = cm['epochs'][0]['sample'], cm['epochs'][-1]['sample']
    require(cursor == f'T + {last / 10230000:.6f} s' and labels.get('cm-sample') == str(last)
            and labels.get('cm-delay') == str(last % 204600) and labels.get('cm-state') == 'Locked'
            and labels.get('cm-doppler') == f"{cm['epochs'][-1]['doppler_hz']:+.2f} Hz",
            f'Wrong CM replay endpoint at {cursor}')
    audit.update(check_cm_csv(path, cm))
    audit.update(first_sample=first, last_sample=last, first_s=first / 10230000, last_s=last / 10230000)
    cursor, path, _, _ = launch(binary, db, 'return-l1', [tap(.25, 'record-1'), tap(.8, 'last-epoch'),
                                  tap(1.35, 'view-observations')], saved, audit, export_key='export')
    before = report['v06']['restart']
    require(cursor == before['cursor'] and path.read_bytes() == BASE.read_bytes(),
            'Returning to G28 L1 after CM changed time or CSV')
    audit['passed'] = True

    events = [tap(.25, 'record-1'), tap(.8, 'last-epoch'), tap(1.35, 'view-observations'), tap(1.9, 'commands')]
    cursor, path, _, _ = launch(binary, db, 'keyed-l1', events, saved, report, export_key='export-signal-csv')
    require(cursor == before['cursor'], 'Signal-keyed export changed the L1 replay time')
    settings, run = map(json.loads, original[0][-2:])
    report['keyed-l1'].update(check_legacy_csv(path, run['epochs'], settings['sample_rate_hz'] // 1000,
                                               demo=False, keyed=True), passed=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--legacy-only', action='store_true', help='Only verify the default 0.5 and 0.6 exports')
    args = parser.parse_args()
    binary, out = args.binary.resolve(strict=True), args.out.resolve()
    require(sys.platform == 'darwin' and binary.is_file() and os.access(binary, os.X_OK), 'Need macOS Rune binary')
    require(OUTPUT == OUTPUT.resolve() and OUTPUT in out.parents, f'Use a new directory under {OUTPUT}')
    out.mkdir(parents=True, exist_ok=False)
    report = dict(binary=str(binary), binary_sha256=digest(binary), legacy_only=args.legacy_only, passed=False)
    inputs = [DEMO, L1, BASE] if args.legacy_only else list(FIXTURES)
    try:
        report['inputs'] = {str(p): digest(p) for p in inputs}
        require(all(report['inputs'][str(p)] == FIXTURES[p] for p in inputs), 'Fixture digest mismatch')
        legacy(binary, out, DEMO, report)
        db, original = legacy(binary, out, L1, report)
        if not args.legacy_only:
            check_cm(binary, db, original, report)
        require(digest(binary) == report['binary_sha256'] and all(digest(p) == FIXTURES[p] for p in inputs),
                'Binary or fixtures changed')
        report['passed'] = True
    except Exception as error:
        report['error'] = str(error)
        raise
    finally:
        save(out / 'summary.json', report)
        print(out / 'summary.json', flush=True)


if __name__ == '__main__':
    main()
