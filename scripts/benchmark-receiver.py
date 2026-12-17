#!/usr/bin/env python3
"""One release pass, no A/B aggregation. Run from any directory with Python 3 on macOS/Linux."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import sqlite3
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'target/rc070/bench'
CTTC = '2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN'
MODES = ('serial', 'acq', 'track', 'both')
FILES = {
    'cttc': (ROOT / 'target/rc060/verified/data' / CTTC / (CTTC + '.dat'),
             '6489a6630784478f144f20bf872848410dee3b54a20fd8d1bdd9258afccf2976'),
    'nav': ('brdc0940.13n', '60ca01fd56d7fe0a1d0bdeb83c6b6f0a93067cb151dfcfffc4bb7bfe3e2e9077'),
    'labsat4': (ROOT / 'data/labsat4/File_L1C(A).dat',
                '62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b'),
}


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(4 << 20), b''):
            sha.update(block)
    return sha.hexdigest()


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def build(env):
    data = subprocess.check_output(['cargo', 'test', '--offline', '--release', '--locked',
                                    '-p', 'gnss-core', '--test', 'receiver_benchmark',
                                    '--no-run', '--message-format=json-render-diagnostics'],
                                   cwd=ROOT, env=env, text=True)
    return next(item['executable'] for item in map(json.loads, data.splitlines())
                if item.get('executable') and item['target']['name'] == 'receiver_benchmark')


def labsat_reference(path):
    """Compare saved channel transitions with the bounded event list in a closed 0.6 library."""
    uri = path.resolve().as_uri() + '?mode=ro&immutable=1'
    db = sqlite3.connect(uri, uri=True)
    try:
        rows = db.execute("SELECT id, settings, snapshot FROM analysis_runs WHERE outcome='Complete' AND samples=1121845248").fetchall()
    finally:
        db.close()
    if len(rows) != 1:
        raise ValueError('Expected exactly one complete LabSat 4 L1 run in the reference library')
    run_id, settings, snapshot = rows[0]
    run = json.loads(snapshot)
    previous = {}
    trials = losses = saved = truncated = capped = observations = 0
    for epoch in run['epochs']:
        telemetry = epoch['telemetry']
        current = {sat['prn']: sat['channel'] for sat in telemetry['satellites']}
        observations += len(current)
        failed = {f'LOSS G{prn:02}' for prn, state in current.items()
                  if state == 'Lost' and previous.get(prn) == 'Tracking'}
        losses += sum(state == 'Lost' and previous.get(prn) in ('Healthy', 'Suspect')
                      for prn, state in current.items())
        events = telemetry['events']
        recorded = [e for e in events if e.startswith('LOSS ')]
        limited = any(e.startswith('MORE ') for e in events)
        missing = failed.difference(recorded)
        if (missing and not limited) or set(recorded) - failed or len(set(recorded)) != len(recorded):
            raise ValueError(f"Unexplained LOSS at sample {epoch['start_sample']}")
        trials += len(failed)
        saved += len(recorded)
        capped += limited
        truncated += len(missing)
        previous = current
    return dict(path=str(path), run_id=run_id, settings=json.loads(settings), samples=run['samples'],
                scans=run['scans'], snapshots=len(run['epochs']), observations=observations,
                trial_stops=trials, lock_losses=losses, saved_loss=saved,
                capped_snapshots=capped, omitted_loss=truncated)


def measure(binary, test, mode, folder, env):
    log = folder / f'{test}-{mode}.log'
    load = os.getloadavg()
    with log.open('x') as output:
        start = time.monotonic()
        with subprocess.Popen([binary, '--ignored', '--exact', test, '--nocapture'],
                              cwd=ROOT, stdout=output, stderr=subprocess.STDOUT,
                              env=dict(env, B1_MODE=mode)) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
        elapsed = time.monotonic() - start
    text = log.read_text()
    if status or '1 passed' not in text:
        raise RuntimeError(f'{log}\n{text[-1200:]}')
    metrics = {}
    for line in text.splitlines():
        if line.startswith('B1 '):
            for pair in line.split()[1:]:
                key, value = pair.split('=')
                metrics[key] = value if key.endswith('_hash') else json.loads(value)
    if not metrics:
        raise RuntimeError(f'No metrics in {log}')
    metrics.update(test=test, mode=mode, load=load, log=log.name, process_s=elapsed,
                   user_s=usage.ru_utime, system_s=usage.ru_stime,
                   peak_rss_bytes=usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024))
    print(test, mode, metrics.get('wall_s', metrics.get('seconds')), flush=True)
    return metrics


def run(args, folder, report):
    env = dict(os.environ, CARGO_TARGET_DIR=str(OUT / 'build'), B1_THREADS=str(args.threads),
               B1_SCANS=str(args.scans), B1_TRACK_MS=str(args.track_ms))
    env.pop('B1_MS', None)
    if args.ms is not None:
        env['B1_MS'] = str(args.ms)
    datasets = ['cttc', 'labsat4'] if args.dataset == 'all' else [args.dataset]
    for name in datasets + (['nav'] if 'cttc' in datasets and args.workload != 'micro' else []):
        default, expected = FILES[name]
        if name == 'nav':
            path = Path(env['GNSSCOPE_CTTC_IQ']).with_name(default)
        else:
            key = 'GNSSCOPE_' + name.upper() + '_IQ'
            path = Path(env.get(key, default)).resolve()
            env[key] = str(path)
        report['inputs'][name] = entry = dict(path=str(path), expected_sha256=expected)
        if not path.is_file():
            report['status'] = 'SKIP_MISSING_INPUT'
            raise FileNotFoundError(path)
        entry.update(bytes=path.stat().st_size, sha256=digest(path))
        if entry['sha256'] != expected:
            raise ValueError(f'Input checksum mismatch: {path}')
    if args.reference_library:
        if 'labsat4' not in datasets or args.ms or args.workload == 'micro':
            raise ValueError('Reference comparison requires a full LabSat 4 stream')
        library = Path(args.reference_library).resolve()
        if not library.is_file():
            report['status'] = 'SKIP_MISSING_INPUT'
            raise FileNotFoundError(library)
        reference = labsat_reference(library)
        report['labsat4_reference'] = reference
        if (reference['snapshots'], reference['observations'], reference['saved_loss'],
                reference['lock_losses']) != (1346, 43072, 414, 0):
            raise ValueError('LabSat 4 library differs from recorded v0.6.0 counts')
    binary = build(env)
    report.update(binary=binary, binary_sha256=digest(Path(binary)), rustc=command('rustc', '-Vv'),
                  git=command('git', 'rev-parse', 'HEAD'), rustflags=env.get('RUSTFLAGS', ''),
                  changes=command('git', 'status', '--short', '--', 'crates/gnss-core', __file__),
                  cpu=command('sysctl', '-n', 'machdep.cpu.brand_string') if sys.platform == 'darwin' else platform.processor())
    for data in datasets:
        if args.workload != 'stream':
            for test in (['labsat4_pcps'] if data == 'labsat4' else []) + [data + '_tracking']:
                report['runs'].append(measure(binary, test, 'isolated', folder, env))
        if args.workload == 'micro':
            continue
        reference = None
        for mode in MODES if args.mode == 'all' else [args.mode]:
            row = measure(binary, data + '_stream', mode, folder, env)
            report['runs'].append(row)
            if data == 'labsat4' and args.reference_library:
                for key in ('samples', 'scans', 'trial_stops', 'lock_losses'):
                    if row[key] != report['labsat4_reference'][key]:
                        raise ValueError(f'LabSat 4 {mode} {key} differs from v0.6.0 library')
            result = {k: row[k] for k in ('samples', 'first_fix_ms', 'events', 'events_hash',
                      'pvt_hash', 'raw_observations', 'observations_hash', 'state_hash',
                      'converged', 'trial_stops', 'lock_losses')}
            if reference is None:
                reference = result
                row['equivalence'] = 'reference' if args.mode == 'all' else 'unchecked'
            elif result != reference:
                row['equivalence'] = 'mismatch'
                raise ValueError(f'{data} {mode} differs from serial')
            else:
                row['equivalence'] = 'matches_serial'
    report['status'] = 'PASS_INITIAL'


def write_tables(folder, report):
    """One self-contained table per input, with a link to the exact run settings."""
    for dataset in ('cttc', 'labsat4'):
        rows = [r for r in report['runs'] if r['test'].startswith(dataset + '_')]
        if not rows:
            continue
        lines = [f"# {dataset} · {report['status']}", '',
                 f"[Run manifest](report.json) · {report['settings']['threads']} DSP workers · release · peak only",
                 '', f"IQ SHA-256 `{report['inputs'][dataset]['sha256']}`", '']
        if dataset == 'labsat4' and 'labsat4_reference' in report:
            ref = report['labsat4_reference']
            lines += [f"0.6 reference · {ref['snapshots']} snapshots · {ref['observations']} satellite rows · "
                      f"{ref['trial_stops']} trial stops · {ref['lock_losses']} confirmed losses. "
                      f"{ref['saved_loss']} LOSS lines saved, {ref['omitted_loss']} omitted in capped snapshots.", '']
        for r in rows:
            if r['mode'] != 'isolated':
                continue
            if 'ms_per_scan' in r:
                metric = f"{r['ms_per_scan']:.3f} ms/scan, {r['scans']} scans, {r['power_payload_bytes']/2**20:.2f} MiB logical full grid (f64, before tiling)"
            else:
                metric = f"{r['us_per_channel_ms']:.3f} µs/channel/ms, {r['iterations']} iterations"
            lines.extend([f"[{r['test']}]({r['log']}) {metric}, {r['peak_rss_bytes']/2**20:.2f} MiB peak RSS", ''])
        streams = [r for r in rows if r['mode'] != 'isolated']
        if streams:
            lines += ['| Metric | ' + ' | '.join(f"[{r['mode']}]({r['log']})" for r in streams) + ' |',
                      '|---|' + '---:|' * len(streams)]
            for key in streams[0]:
                if key in ('mode', 'test', 'load', 'log'):
                    continue
                values = []
                for row in streams:
                    value = row.get(key)
                    values.append(f'{value:.6f}' if isinstance(value, float) else str(value) if value is not None else '—')
                lines.append(f'| `{key}` | ' + ' | '.join(values) + ' |')
        lines.extend([''] + report['notes'])
        (folder / f'{dataset}.md').write_text('\n'.join(lines) + '\n', encoding='utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dataset', choices=['all', 'cttc', 'labsat4'], default='all')
    parser.add_argument('--workload', choices=['all', 'micro', 'stream'], default='all')
    parser.add_argument('--mode', choices=['all', *MODES], default='all')
    parser.add_argument('--threads', type=int, default=4)
    parser.add_argument('--scans', type=int, default=3)
    parser.add_argument('--track-ms', type=int, default=10000)
    parser.add_argument('--ms', type=int, help='stream prefix in ms (default EOF including partial ms)')
    parser.add_argument('--reference-library', help='read-only comparison with a closed 0.6 LabSat 4 SQLite library')
    args = parser.parse_args()
    if any(n <= 0 for n in (args.threads, args.scans, args.track_ms)) or (args.ms is not None and args.ms < 10):
        parser.error('positive counts and at least 10 ms required')
    folder = OUT / datetime.datetime.now().strftime('%Y%m%d-%H%M%S-%f')
    folder.mkdir(parents=True)
    print(folder, flush=True)
    report = dict(status='FAILED', settings=vars(args), inputs={}, runs=[], platform=platform.platform(),
                  logical_cpus=os.cpu_count(), profile='release --locked --offline', grids_retained=False,
                  notes=[
                      'Single pass after SHA256 read, OS cache uncontrolled. Load averages before each child.',
                      'Process CPU and peak RSS from wait4 include harness, setup, micro warmup and audit. power_payload_bytes is the size of an untiled logical f64 grid. Use scripts/perf2.py check to measure temporary power storage.',
                      'Stream wall starts before runner initialization after IQ open, ends after last callback. No desktop snapshots, SQLite or UI.',
                      'Tracking batch includes scheduling, correlator and navigation worker sums (overlap across threads) and serial nav merge. Do not add them.',
                      'First fix is first converged PVT. Null means none. Same-build hashes cover ordered events, raw pseudoranges before solving (included in PVT time) and final state.',
                      'Trial stops include both Absent and Lost before Healthy. No persisted row counts are inferred.'])
    try:
        run(args, folder, report)
    except Exception as error:
        report['error'] = str(error)
        print(report['status'], error, file=sys.stderr)
        return 2 if report['status'].startswith('SKIP') else 1
    finally:
        (folder / 'report.json').write_text(json.dumps(report, indent=2, allow_nan=False) + '\n')
        write_tables(folder, report)
    return 0


if __name__ == '__main__':
    sys.exit(main())
