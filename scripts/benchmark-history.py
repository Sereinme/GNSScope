#!/usr/bin/env python3
"""macOS GNSScope history benchmark. Default is five timed A/B pairs after warmup."""
import argparse
import datetime
import hashlib
import json
import os
import platform
import re
import runpy
import shutil
import sqlite3
import statistics
import subprocess
import sys
from collections import defaultdict
from itertools import groupby
from contextlib import closing
from pathlib import Path

replay = runpy.run_path(str(Path(__file__).with_name('benchmark-replay.py')))
ROOT = replay['ROOT']
require, digest, save, tap = (replay[k] for k in ('require', 'digest', 'save', 'tap'))
BASE = ROOT / 'target/rc070/round2/clean-build/release/gnsscope'
OUT = ROOT / 'target/rc070/round3/dev-bench'
L1 = ROOT / 'target/rc060/pass6/l1.sqlite3'
DEMO = ROOT / 'target/rc060/v05/seed.sqlite3'
IQ = ROOT / 'data/labsat4/File_L1C(A).dat'
EXPECTED = dict(baseline='c25cb3f3566b648c55753643759ff8fa092fc2449a6a288329e6d8363872c301',
                l1='09b4ff2b0870849c4e9d3abf18d90596442382d3b6ed71c33b4f9422e6629ed8',
                demo='6265e1088be1ec997a833e3ecb3fb02408ef5972179597247aeebd24e08fa0ba',
                iq=replay['IQ_SHA'])
SCENES = ('startup', 'static', 'playback', 'switch', 'rapid', 'background')
TARGETS = dict(startup=[1], static=[1], playback=[1], switch=[1, 3, 2, 4, 3],
               rapid=[1, 2, 3, 4], background=[1, 5, 3, 6])


def readonly(path):
    wal = Path(str(path) + '-wal')
    require(not wal.exists() or not wal.stat().st_size, f'Uncheckpointed WAL: {path}')
    return closing(sqlite3.connect(path.resolve().as_uri() + '?mode=ro&immutable=1', uri=True))


def records(db):
    require(db.execute('pragma integrity_check').fetchall() == [('ok',)], 'SQLite integrity check')
    require(not db.execute('pragma foreign_key_check').fetchall(), 'SQLite foreign keys')
    result = {}
    for row in db.execute('SELECT id, source, outcome, started_at, samples, scans, detected, message, '
                          'settings, CAST(snapshot AS BLOB) FROM analysis_runs ORDER BY id'):
        result[row[0]] = dict(metadata=list(row[1:-1]), bytes=len(row[-1]),
                              sha256=hashlib.sha256(row[-1]).hexdigest())
    return result


def fixture(path):
    with readonly(DEMO) as db:
        demo, = db.execute('SELECT * FROM analysis_runs')
        require(demo[1:3] == ('"Demo"', 'Complete'), 'Unexpected 0.5 seed')
    with readonly(L1) as src, closing(sqlite3.connect(path)) as db:
        src.backup(db)
        # Each id owns its full original TEXT payload, not a view, reference or truncated run.
        for i in (2, 3, 4):
            db.execute('INSERT INTO analysis_runs SELECT ?,source,outcome,started_at+?,samples,scans,'
                       'detected,message,snapshot,settings FROM analysis_runs WHERE id=1', (i, i))
        db.execute('INSERT INTO analysis_runs VALUES (5,?,?,?,?,?,?,?,?,?)', demo[1:])
        db.executescript('''
            CREATE TABLE bench_writes (seq INTEGER PRIMARY KEY, session TEXT);
            CREATE TRIGGER bench_insert AFTER INSERT ON workbench_preferences
              WHEN new.name='analysis_workspace' BEGIN
              INSERT INTO bench_writes(session) VALUES (new.value); END;
            CREATE TRIGGER bench_update AFTER UPDATE ON workbench_preferences
              WHEN new.name='analysis_workspace' BEGIN
              INSERT INTO bench_writes(session) VALUES (new.value); END;
        ''')
        db.commit()
        inventory = records(db)
        require(list(inventory) == [1, 2, 3, 4, 5] and inventory[1]['bytes'] > 49000000 and
                all(inventory[i]['sha256'] == inventory[1]['sha256'] for i in (2, 3, 4)), 'Fixture')
        return inventory


def wait(t, key, timeout=20):
    return dict(t=t, type='move', key=key, wait_s=timeout)


def mark(t, name):
    return dict(t=t, type='mark', name=name)


def scenario(scene, seconds):
    def loaded(t, record):
        # Events replaces the observations table. Applying a replay resets the
        # event log, so an old table cannot satisfy this barrier. Check ids too.
        return [wait(t, 'source-type' if record == 5 else 'observations-panel'),
                mark(t + .02, f'ready-{record}')]

    events = loaded(.6, 1)
    end = 4.5
    if scene == 'startup':
        end = 1.25
    elif scene == 'playback':
        events += [tap(.75, 'first-epoch'), tap(1.1, 'play')]
    elif scene == 'switch':
        for i, record in enumerate(TARGETS[scene][1:]):
            t = 1.1 + 1.1 * i
            events += [tap(t-.35, 'events'), wait(t-.15, 'event-rows'),
                       tap(t, f'record-{record}'), *loaded(t + .65, record)]
        events += [tap(5.4, 'last-epoch')]
        end = 6.0
    elif scene == 'rapid':
        events += [tap(.75, 'events'), wait(.95, 'event-rows')]
        for i, record in enumerate(TARGETS[scene][1:]):
            events.append(dict(tap(1.1 + .05 * i, f'record-{record}'), hold=.018))
        events += [*loaded(1.95, 4), tap(2.2, 'last-epoch')]
        end = 3.5
    elif scene == 'background':
        # Keep real frames ticking throughout the receiver run. A blocking wait for
        # record-6 here would exclude the callback frames from Rune's CPU sample.
        events += [dict(t=.8, drop_files=dict(paths=[str(IQ)], at=[760, 380])),
                   tap(1.65, 'start-analysis'), wait(2.0, 'runs-progress'), tap(2.2, 'record-5'),
                   *loaded(2.65, 5), tap(2.9, 'jump-LOSS'), tap(3.35, 'events'),
                   tap(3.8, 'event-33'), tap(4.25, 'loss-review-compare'), tap(4.7, 'loss-compare-g31'),
                   wait(5.1, 'analysis-right'), wait(5.2, 'runs-progress'), tap(5.4, 'play'),
                   tap(6.6, 'play'), tap(7, 'view-observations'), tap(7.4, 'events'),
                   wait(7.65, 'event-rows'), tap(7.9, 'record-3'), *loaded(8.65, 3),
                   wait(8.85, 'runs-progress'), tap(9, 'first-epoch'), tap(9.4, 'play'),
                   mark(seconds, 'completion-check'), wait(seconds + .05, 'record-6', 420),
                   tap(seconds + .12, 'events'), wait(seconds + .3, 'event-rows'),
                   tap(seconds + .45, 'record-6'), *loaded(seconds + .85, 6),
                   tap(seconds + 1.2, 'last-epoch')]
        end = seconds + 2
    return events, end


def launch(folder, binary, seed, scene, seconds, sha):
    folder.mkdir()
    db = folder / 'runs.sqlite3'
    shutil.copyfile(seed, db)
    events, end = scenario(scene, seconds)
    save(folder / 'input.json', events)
    cmd = ['/usr/bin/time', '-l', str(binary), '--size', '1568x900', '--chrome', '--scale', '1',
           '--realtime', '--at', str(end), '--script', str(folder / 'input.json'),
           '--tree', str(folder / 'run.tree')]
    env = dict(GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', GNSSCOPE_RUNE_LIBRARY=str(db), LC_ALL='C')
    save(folder / 'command.json', dict(argv=cmd, env=env, sha256=sha, load=os.getloadavg()))
    print(folder, flush=True)
    with (folder / 'run.log').open('x') as log:
        subprocess.run(cmd, cwd=ROOT, env={**os.environ, **env}, stdout=log, stderr=log,
                       check=True, timeout=end + 480)
    return end


def check_trace(log, scene, candidate):
    targets = TARGETS[scene]
    applied = []
    requested = []
    ready = []
    stages = defaultdict(list)
    for line in log.splitlines():
        if line.startswith('rune-mark ready-'):
            record = int(line.split()[1].split('-')[1])
            require(applied and applied[-1] == record, f'Wrong replay at barrier {line}')
            ready.append(record)
        for event in replay['timings'](line):
            stage, record, result = (event[k] for k in ('stage', 'record', 'result'))
            stages[stage].append((record, result))
            require(result not in ('error', 'missing', 'save_error'), line)
            if stage == 'replay_request':
                requested.append(record)
            if candidate and stage == 'replay_apply':
                require(requested and requested[-1] == record and result == 'ok', f'Stale apply: {line}')
                applied.append(record)
            if not candidate and stage == 'replay_load':
                applied.append(record)
    require(ready == ([1, 4] if scene == 'rapid' else targets), f'Barriers: {ready}')
    if candidate:
        require(requested == targets, f'Requests: {requested}')
        require(stages['replay_request'] == [(i, 'memory' if i == 6 else 'queued') for i in targets],
                'Unexpected request path')
        # A synchronous memory hit or a small demo may never build a loading view.
        feedback = [(i, r) for i, r in stages['replay_feedback'] if i not in (5, 6)]
        require(feedback == [(i, 'view') for i in targets if i not in (5, 6)], 'Missing view feedback')
    if candidate and scene == 'rapid':
        require(applied == [1, 4], f'Rapid requests did not overlap cleanly: {applied}')
    else:
        require(applied == targets, f'Applied records: {applied}')
    for stage in ['replay_load'] + (['replay_query', 'replay_decode', 'replay_validate'] if candidate else []):
        observed = stages[stage]
        if candidate and scene == 'rapid':
            observed = [(i, r) for i, r in observed if i not in (2, 3)]
        expected = [(i, 'memory' if i == 6 else 'sqlite') for i in applied] if stage == 'replay_load' else [
            (i, 'ok') for i in applied if i != 6]
        require(observed == expected, f'{stage}: {observed}, expected {expected}')
    if scene == 'background':
        for stage, result in dict(snapshot_pack='ok', sqlite_commit='Complete', receiver_to_saved='Complete',
                                  ui_final_callback='Complete').items():
            require(stages[stage] == [(6, result)], f'{stage}: {stages[stage]}')
        require(log.index('stage=ui_final_callback') < log.index('rune-mark completion-check'),
                'Completion outside timed window. Increase --background-seconds for both binaries')
    return applied


def inspect_run(folder, scene, inventory, candidate, end):
    log = (folder / 'run.log').read_text()
    trace = replay['timings'](log)
    save(folder / 'timings.json', trace)
    values, _ = replay['metrics'](log, record=None)
    require(values['frames_after_first'] == round(end * 60), 'Unexpected frame count')
    applied = check_trace(log, scene, candidate)
    target = applied[-1]
    tree = json.loads((folder / 'run.tree').read_text())
    elements = {e['key']: e for e in tree['elements'] if e.get('key')}
    require(not tree['warnings'] and tree['viewport'] == [1568, 900] and tree['scale'] == 1,
            'Unexpected viewport or Rune warnings')
    require([e.get('text') for e in tree['elements'] if e.get('key') == 'inspector-run-id'] == [f'#{target}']
            and elements['run-status']['text'] == 'Replay · Complete'
            and not any(k.startswith(('replay-status-', 'replay-retry-', 'replay-cancel-')) for k in elements),
            'Wrong or pending replay in final tree')
    cursor = elements['cursor-time']['text']
    epoch = elements['receiver-status']['text'].removeprefix('Epoch ')
    if scene == 'playback':
        require(elements['play']['label'] == 'Pause replay' and re.fullmatch(r'T \+ 3\.\d{3} s', cursor)
                and 1 < int(epoch.split()[0]) < 1346, f'Playback did not advance: {cursor}')
    else:
        require(cursor == 'T + 109.662 s' and epoch == '1346 / 1346' and elements['play']['label'] == 'Play replay',
                f'Wrong endpoint: {cursor}, {epoch}')
    with readonly(folder / 'runs.sqlite3') as db:
        after = records(db)
        workspace = json.loads(db.execute("SELECT value FROM workbench_preferences WHERE name='analysis_workspace'").fetchone()[0])
        writes = [json.loads(row[0]) for row in db.execute('SELECT session FROM bench_writes ORDER BY seq')]
    save(folder / 'integrity.json', dict(records=after, writes=writes, workspace=workspace))
    sequence = [i for i, _ in groupby([1] + [w['run_id'] for w in writes])]
    require(sequence == applied and workspace['run_id'] == target, f'Workspace order: {sequence} vs {applied}')
    if scene == 'background':
        new = after.pop(6)
        old = inventory[1]
        require(new['sha256'] == old['sha256'] and new['metadata'][:2] == old['metadata'][:2]
                and new['metadata'][3:] == old['metadata'][3:], 'L1 recomputation differs')
    require(after == inventory, 'Historical record changed')
    return dict(metrics=values, trace=trace, applied=applied, workspace_ids=sequence,
                cursor=cursor, epoch=epoch, integrity=True, over_100_ms=values['frame_max_ms'] > 100)


def summarize(rows):
    groups = defaultdict(list)
    for row in rows:
        groups[row['scene'], row['version']].append(row)
    stats = defaultdict(dict)
    for (scene, version), runs in groups.items():
        medians = {k: statistics.median(r['metrics'][k] for r in runs) for k in runs[0]['metrics']}
        times = defaultdict(list)
        for run in runs:
            for e in run['trace']:
                times[f"{e['stage']}/{e['record']}/{e['result']}"].append(e['elapsed_us'] / 1000)
        stats[scene][version] = dict(median=medians, runs_over_100_ms=sum(r['over_100_ms'] for r in runs),
                                     stages_ms={k: dict(count=len(v), median=statistics.median(v), samples=v)
                                                for k, v in times.items()})
    return stats


def evaluate(stats, rows):
    checks = {}
    for scene in ('static', 'playback'):
        base, trial = (stats[scene][v]['median']['frame_p95_ms'] for v in replay['VERSIONS'])
        checks[scene] = dict(regression_pct=100 * (trial / base - 1), passed=trial <= 1.1 * base)
    background = [r for r in rows if r['scene'] == 'background' and r['version'] == 'candidate']
    worst = max(r['metrics']['frame_p95_ms'] for r in background)
    checks['background'] = dict(worst_p95_ms=worst, passed=len(background) == 5 and worst <= 12
                                and not any(r['over_100_ms'] for r in background))
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--baseline-only', action='store_true', help='One diagnostic pass without acceptance')
    mode.add_argument('--candidate', type=Path, help='Frozen round-three executable')
    parser.add_argument('--candidate-sha256')
    parser.add_argument('--background-seconds', type=int, default=28)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    require(out.is_relative_to(OUT.resolve()) and out != OUT.resolve() and not out.exists(),
            f'Choose a new directory below {OUT}')
    require(args.background_seconds >= 28, 'Background window must be at least 28 seconds')
    paths = dict(baseline=BASE, l1=L1, demo=DEMO, iq=IQ)
    versions = ['baseline']
    if args.candidate:
        paths['candidate'] = args.candidate.resolve()
        versions.append('candidate')
    hashes = {k: digest(p) for k, p in paths.items()}
    require(all(hashes[k] == v for k, v in EXPECTED.items()), f'Frozen input mismatch: {hashes}')
    if args.candidate:
        require(hashes['candidate'] != hashes['baseline'] and args.candidate_sha256 in (None, hashes['candidate']),
                'Identical or unexpected candidate')
    out.mkdir(parents=True)
    seed = out / 'seed.sqlite3'
    inventory = fixture(seed)
    save(out / 'manifest.json', dict(argv=sys.argv, platform=platform.platform(), started=datetime.datetime.now().isoformat(),
                                      paths={k: str(p) for k, p in paths.items()}, sha256=hashes,
                                      seed_sha256=digest(seed), records=inventory,
                                      scripts={p.name: digest(p) for p in [Path(__file__), ROOT/'scripts/benchmark-replay.py']}))
    rows = []
    for pair in ([1] if args.baseline_only else range(6)):
        for version in (versions if not pair or pair % 2 else versions[::-1]):
            batch = out / (f'pair-{pair:02}-{version}' if pair else f'warmup-{version}')
            batch.mkdir()
            for scene in SCENES:
                folder = batch / scene
                require(digest(paths[version]) == hashes[version], 'Executable changed')
                end = launch(folder, paths[version], seed, scene, args.background_seconds, hashes[version])
                result = inspect_run(folder, scene, inventory, version == 'candidate', end)
                row = dict(pair=pair, version=version, scene=scene, sha256=hashes[version], **result)
                save(folder / 'summary.json', row)
                if pair:
                    rows.append(row)
    require(all(digest(path) == hashes[k] for k, path in paths.items()), 'Executable or input changed')
    stats = summarize(rows)
    checks = None if args.baseline_only else evaluate(stats, rows)
    save(out / 'report.json', dict(statistics=stats, runs=rows, checks=checks, sha256=hashes))
    print(out / 'report.json', checks)
    if checks and not all(c['passed'] for c in checks.values()):
        raise SystemExit('Desktop performance thresholds failed')


if __name__ == '__main__':
    main()
