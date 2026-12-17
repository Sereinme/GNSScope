"""Serial macOS LabSat 4 desktop replay A/B. Always use a fresh --out directory."""

import argparse
import csv
import hashlib
import json
import os
import re
import shutil
import sqlite3
import statistics
import subprocess
from collections import Counter
from contextlib import closing
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
IQ_SHA = '62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b'
BASE_SHA = '27e75e33dca6132cf44db3d894ffb83d991bb8f19361bc2ba27afe2d28d20095'
VERSIONS = ('baseline', 'candidate')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as src:
        for block in iter(lambda: src.read(4 << 20), b''):
            sha.update(block)
    return sha.hexdigest()


def save(path, data):
    with path.open('x', encoding='utf-8') as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write('\n')


def snapshot(path):
    wal = Path(str(path) + '-wal')
    require(not wal.exists() or not wal.stat().st_size, f'Uncheckpointed WAL: {path}')
    with closing(sqlite3.connect(path.resolve().as_uri() + '?mode=ro&immutable=1', uri=True)) as db:
        row, = db.execute('SELECT id,outcome,samples,scans,settings,CAST(snapshot AS BLOB) FROM analysis_runs')
    require(row[:4] == (1, 'Complete', 1121845248, 116) and row[4] and row[5], f'Bad run: {path}')
    return row


def reconcile(raw):
    run = json.loads(raw)
    require((run['samples'], run['scans'], len(run['epochs'])) == (1121845248, 116, 1346), 'Bad snapshot')
    previous, healthy, transitions, capped = {}, set(), Counter(), []
    explicit = trials = confirmed = 0
    for i, epoch in enumerate(run['epochs']):
        t = epoch['telemetry']
        current = {sat['prn']: sat['channel'] for sat in t['satellites']}
        require(len(t['satellites']) == 32 and current.keys() == set(range(1, 33)), f'PRNs at {i}')
        failed = set()
        for prn, state in current.items():
            old = previous.get(prn)
            if old == state:
                continue
            transitions[f'{old or "initial"}->{state}'] += 1
            if state == 'Healthy':
                healthy.add(prn)
            if state == 'Lost':
                if prn in healthy or old in ('Healthy', 'Suspect'):
                    confirmed += 1
                else:
                    require(old == 'Tracking', f'Unexpected Lost at {i}, G{prn:02}')
                    failed.add(prn)
        previous = current
        events = [e for e in t['events'] if e.startswith('LOSS')]
        recorded = {p for p in failed if f'LOSS G{p:02}' in events}
        require(len(recorded) == len(events), f'Unmatched or duplicate LOSS at {i}')
        explicit += len(events)
        trials += len(failed)
        missing = sorted(failed - recorded)
        if missing:
            marker, = [e for e in t['events'] if e.startswith('MORE ')]
            match = re.fullmatch(r'MORE \+(\d+) events?', marker)
            require(match and int(match[1]) >= len(missing), f'Unexplained omission at {i}')
            capped.append(dict(epoch=i, start_sample=epoch['start_sample'], not_in_summary=missing, marker=marker))
    require((trials, explicit, trials - explicit, len(capped), confirmed) == (446, 414, 32, 14, 0),
            f'Unexpected loss counts: {transitions}, explicit={explicit}, confirmed={confirmed}')
    return dict(trial_ends=trials, explicit_loss=explicit, confirmed_loss=confirmed,
                omitted=trials - explicit, capped_epochs=capped, transitions=transitions)


def timings(log):
    """Keep all records in emission order, including superseded requests and repeated loads."""
    return [dict(stage=stage, record=int(record), result=result, elapsed_us=int(us))
            for stage, record, result, us in re.findall(
                r'desktop_timing stage=(\w+) record=(-?\d+) result=(\w+) elapsed_us=(\d+)', log)]


def metrics(log, record=1):
    def numbers(pattern):
        match = re.search(pattern, log)
        require(match, f'Missing metric: {pattern}')
        return map(float, match.groups())

    real, user, sys = numbers(r'([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys')
    rss, = numbers(r'(\d+)\s+maximum resident set size')
    footprint, = numbers(r'(\d+)\s+peak memory footprint')
    first, p95, maximum = numbers(r'first frame ([\d.]+) ms, frame cpu .*? p95 ([\d.]+) max ([\d.]+)')
    over, count = numbers(r'over budget (\d+) of (\d+) frames after the first \(16\.67 ms')
    values = dict(real_s=real, user_s=user, sys_s=sys, rss_mib=rss / 2**20, footprint_mib=footprint / 2**20,
                  first_frame_ms=first, frame_p95_ms=p95, frame_max_ms=maximum,
                  over_16_67_ms=int(over), frames_after_first=int(count))
    results = {}
    # Keep the legacy single-run summary and CLI. History callers use the full trace.
    for event in timings(log):
        if event['record'] == record:
            stage = event['stage']
            require(stage not in results, f'Duplicate stage: {stage}')
            results[stage] = event['result']
            values[stage + '_ms'] = event['elapsed_us'] / 1000
    return values, results


def tap(t, key):
    return dict(t=t, type='tap', key=key)


def launch(folder, binary, iq, restart=None):
    folder.mkdir()
    db, tree, script = (folder / name for name in ('runs.sqlite3', 'run.tree', 'input.json'))
    if restart:
        shutil.copyfile(restart, db)
        events = [dict(t=.15, type='move', key='timeline-replay', wait_s=30),
                  tap(.25, 'last-epoch'), tap(.8, 'view-observations'), tap(1.35, 'export'),
                  {'t': 1.7, 'type': 'file-dialog', 'path': str(folder / 'observations.csv')}]
    else:
        events = [dict(t=.27, drop_files=dict(paths=[str(iq)], at=[760, 380])), tap(1.3, 'start-analysis'),
                  dict(t=1.9, type='move', key='record-1', wait_s=420), tap(2.6, 'record-1'), tap(3.15, 'last-epoch')]
    save(script, events)
    cmd = ['/usr/bin/time', '-l', str(binary), '--size', '1568x900', '--chrome', '--scale', '1',
           '--at', '2.65' if restart else '4.1', '--script', str(script), '--tree', str(tree)]
    env = dict(GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', GNSSCOPE_RUNE_LIBRARY=str(db), LC_ALL='C')
    save(folder / 'command.json', dict(argv=cmd, env=env))
    print(folder.name, flush=True)
    with (folder / 'run.log').open('x') as log:
        subprocess.run(cmd, cwd=ROOT, env={**os.environ, **env}, stdout=log, stderr=log, check=True)
    view = json.loads(tree.read_text())
    labels = {e.get('key'): e.get('text') for e in view['elements']}
    require(not view['warnings'] and view['viewport'] == [1568, 900] and view['scale'] == 1
            and labels.get('run-status') == 'Replay · Complete' and labels.get('cursor-time') == 'T + 109.662 s',
            f'Unexpected replay endpoint: {tree}')
    log = (folder / 'run.log').read_text()
    save(folder / 'timings.json', timings(log))
    return metrics(log)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in VERSIONS:
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--baseline-sha256', default=BASE_SHA)
    parser.add_argument('--candidate-sha256')
    parser.add_argument('--input', type=Path, default=ROOT / 'data/labsat4/File_L1C(A).dat')
    parser.add_argument('--pairs', type=int, default=5)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out, iq = args.out.absolute(), args.input.resolve()
    require(args.pairs > 0 and not out.exists(), 'Use positive --pairs and a new --out directory')
    paths = {v: getattr(args, v).resolve() for v in VERSIONS}
    paths['input'] = iq
    hashes = {key: digest(path) for key, path in paths.items()}
    require(hashes['input'] == IQ_SHA and hashes['baseline'] == args.baseline_sha256, 'IQ or baseline SHA-256 mismatch')
    require(hashes['baseline'] != hashes['candidate'] and args.candidate_sha256 in (None, hashes['candidate']),
            'Unexpected or identical candidate SHA-256')
    out.mkdir(parents=True)
    save(out / 'manifest.json', dict(pairs=args.pairs, sha256=hashes))
    reference, rows, errors = None, [], []
    for pair in range(args.pairs + 1):
        for version in (VERSIONS if not pair or pair % 2 else VERSIONS[::-1]):
            folder = out / (f'pair-{pair:02}-{version}' if pair else f'warmup-{version}')
            require(digest(paths[version]) == hashes[version], f'{version} binary changed')
            values, results = launch(folder, paths[version], iq)
            row = snapshot(folder / 'runs.sqlite3')
            if reference is None:
                reference = row
                save(out / 'loss-reconciliation.json', reconcile(row[5]))
            # Exact bytes imply identical transitions and event summaries in every repeat.
            summary = dict(run=folder.name, version=version, pair=pair, metrics=values, timing=results,
                           over_100_ms=values['frame_max_ms'] > 100,
                           samples=row[2], scans=row[3], settings=json.loads(row[4]), snapshot_bytes=len(row[5]),
                           snapshot_sha256=hashlib.sha256(row[5]).hexdigest(), matches_reference=row == reference)
            save(folder / 'summary.json', summary)
            require(row == reference, f'Saved run differs: {folder}')
            if version == 'candidate':
                expected = dict(receiver_to_saved='Complete', snapshot_pack='ok', sqlite_commit='Complete',
                                ui_final_callback='Complete', replay_load='memory')
                if any(results.get(k) != v for k, v in expected.items()):
                    errors.append(f'{folder.name}: timing or memory miss')
                if summary['over_100_ms']:
                    errors.append(f'{folder.name}: frame >100 ms')
            if pair:
                rows.append(summary)

    exports = []
    for version in VERSIONS:
        folder = out / f'export-{version}'
        values, results = launch(folder, paths[version], iq, out / f'warmup-{version}' / 'runs.sqlite3')
        require(snapshot(folder / 'runs.sqlite3') == reference, f'Restart changed {version} snapshot')
        if version == 'candidate' and results.get('replay_load') != 'sqlite':
            errors.append('Restart did not load the saved SQLite snapshot')
        path = folder / 'observations.csv'
        with path.open(newline='', encoding='utf-8') as f:
            reader = csv.reader(f)
            require(next(reader)[:5] == ['source', 'elapsed_ms', 'sample_index', 'prn', 'channel'], 'CSV header')
            count = sum(1 for _ in reader)
        require(count == 43072, f'{version}: {count} observations')
        exports.append(path.read_bytes())
        save(folder / 'summary.json', dict(metrics=values, timing=results, rows=count, sha256=digest(path)))
    require(exports[0] == exports[1], 'CSV bytes differ')
    require(all(digest(path) == hashes[key] for key, path in paths.items()), 'Input or binary changed')
    stats = {}
    for version in VERSIONS:
        measured = [r for r in rows if r['version'] == version]
        samples = [r['metrics'] for r in measured]
        stats[version] = dict(runs_over_100_ms=sum(r['over_100_ms'] for r in measured),
                              over_16_67_ms_total=sum(s['over_16_67_ms'] for s in samples))
        if version == 'candidate':
            stats[version]['memory_hits'] = sum(r['timing'].get('replay_load') == 'memory' for r in measured)
        for key in sorted(set.intersection(*(set(s) for s in samples))):
            series = [s[key] for s in samples]
            stats[version][key] = dict(median=statistics.median(series), min=min(series), max=max(series))
    save(out / 'report.json', dict(sha256=hashes, pairs=args.pairs, statistics=stats, runs=rows,
                                   csv_rows=count, csv_sha256=hashlib.sha256(exports[0]).hexdigest(),
                                   errors=errors, passed=not errors))
    print(out / 'report.json')
    require(not errors, '\n'.join(errors))


if __name__ == '__main__':
    main()
