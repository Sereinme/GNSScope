#!/usr/bin/env python3
"""Compare the frozen B1 tracker and working PERF1 sources with one identical probe."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'target/rc070/round2/perf1'
FROZEN = ROOT / 'target/rc070/final/frozen'
CORE = Path('crates/gnss-core')
PROBE = CORE / 'tests/tracking_perf1_benchmark.rs'
CTTC = '2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN'
FILES = {
    'cttc': (ROOT / 'target/rc060/verified/data' / CTTC / (CTTC + '.dat'),
             '6489a6630784478f144f20bf872848410dee3b54a20fd8d1bdd9258afccf2976'),
    'labsat4': (ROOT / 'data/labsat4/File_L1C(A).dat',
                '62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b'),
}


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(4 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def build(folder, side, report):
    work = folder / side
    # Copy only source and manifests. Never follow the frozen data symlink.
    work.mkdir()
    for name in ('Cargo.toml', 'Cargo.lock'):
        shutil.copyfile(FROZEN / name, work / name)
    shutil.copytree(FROZEN / 'crates', work / 'crates', symlinks=True)
    if side == 'B':
        shutil.copyfile(ROOT / CORE / 'src/receiver/mod.rs', work / CORE / 'src/receiver/mod.rs')
        shutil.copytree(ROOT / CORE / 'src/tracking', work / CORE / 'src/tracking', dirs_exist_ok=True)
    shutil.copyfile(ROOT / PROBE, work / PROBE)
    target = folder / ('build-' + side)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    cmd = ['cargo', 'test', '--release', '--offline', '--locked', '-p', 'gnss-core',
           '--test', PROBE.stem, '--no-run', '--message-format=json-render-diagnostics']
    text = subprocess.check_output(cmd, cwd=work, env=env, text=True)
    binary = Path(next(a['executable'] for a in map(json.loads, text.splitlines())
                       if a.get('executable') and a['target']['name'] == PROBE.stem))
    sources = [work / CORE / 'src/receiver/mod.rs', work / PROBE, work / 'Cargo.lock']
    sources.extend(sorted((work / CORE / 'src/tracking').rglob('*.rs')))
    report['builds'][side] = dict(executable=str(binary), sha256=sha(binary), command=cmd,
                                  sources={str(p.relative_to(work)): sha(p) for p in sources})
    return binary


def measure(folder, exe, data, path, pair, side, args, report):
    name = f'{data}-{pair}-{side}'
    env = dict(os.environ, PERF1_DATA=data, PERF1_IQ=str(path), PERF1_MS=str(args.ms),
               PERF1_WARM=str(args.warm), PERF1_THREADS='1,2,4,auto')
    env.pop('PERF1_PROFILE', None)
    if pair == 0:
        env['PERF1_PROFILE'] = '1'
    report['loads'][name] = os.getloadavg()
    log = folder / (name + '.log')
    with log.open('x') as out:
        subprocess.run([exe, '--exact', 'tracking_perf1', '--ignored', '--nocapture'],
                       cwd=folder / side, env=env, stdout=out, stderr=subprocess.STDOUT, check=True)
    rows = {}
    for line in log.read_text().splitlines():
        if not line.startswith('PERF1 '):
            continue
        _, thread, workers, channels, updates, wall, corr, nav, digest = line.split()
        key = f'{data}/{thread}/{channels}'
        if int(updates) != args.ms * int(channels):
            raise ValueError(f'Incomplete tracking in {name}: {key}')
        rows[key] = dict(workers=int(workers), updates=int(updates), digest=digest,
                         us=float(wall) * 1e6 / int(updates))
        if pair == 0:
            rows[key].update(correlator_sum_s=float(corr), nav_sum_s=float(nav), wall_s=float(wall))
    if len(rows) != 12:
        raise ValueError(f'Incomplete measurement: {log}')
    report['runs'][name] = rows
    return rows


def summarize(folder, report, quick):
    lines = ['# PERF1 tracking · ' + ('quick' if quick else 'paired'), '',
             'A is frozen B1. B overlays receiver/mod.rs and tracking only. Times are µs/channel/ms.',
             'Each sample is a contiguous segment mean. Tables show the median and min–max across runs.',
             'The profile pass enables B1 timers and is excluded. CPU load, digests, settings and binaries are in [report.json](report.json).', '',
             '| Input / pool / channels | A | B | Reduction | Target |', '|---|---:|---:|---:|---|']
    passed = True
    for key, values in report['measurements'].items():
        a, b = values['A'], values['B']
        reduction = 100 * (1 - statistics.median(b) / statistics.median(a))
        threshold = 15 if int(key.split('/')[-1]) > 2 else -5
        passed &= reduction >= threshold
        values.update(reduction_pct=reduction, threshold_pct=threshold, meets=reduction >= threshold)
        cells = [f'{statistics.median(v):.3f} ({min(v):.3f}–{max(v):.3f})' for v in (a, b)]
        lines.append(f"| {key} | {cells[0]} | {cells[1]} | {reduction:.2f}% | {'met' if values['meets'] else 'miss'} |")
        print(key, *cells, f'{reduction:.2f}%')
    lines += ['', 'Input starts with recorded PCPS detections. CTTC G01/G11/G17/G20/G32 and LabSat 4 G31/G28/G03/G10/G16/G25/G26/G29/G32 use prefixes of 1, 2 and all PRNs.',
              'Each call processes one millisecond with the production tracking scheduler and admission logic. No cross-ms batching.',
              'I/O, acquisition, event hashing, PVT and desktop work are outside the timer. Results cover tracking only.']
    (folder / 'tracking.md').write_text('\n'.join(lines) + '\n')
    return passed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--quick', action='store_true', help='one tuning pair, no formal verdict')
    parser.add_argument('--pairs', type=int, default=5)
    parser.add_argument('--ms', type=int, default=3000)
    parser.add_argument('--warm', type=int, default=2100)
    args = parser.parse_args()
    if args.pairs < 5 or args.ms < 1 or args.warm < 1:
        parser.error('Use >=5 pairs or --quick, and positive measured/warmup durations')
    if args.quick:
        args.pairs = 1
    folder = OUT / datetime.datetime.now().strftime('%Y%m%d-%H%M%S-%f')
    folder.mkdir(parents=True)
    print(folder, flush=True)
    report = dict(settings=vars(args), status='FAILED', builds={}, loads={}, runs={}, inputs={},
                  measurements={}, machine=platform.platform(), rustc=subprocess.check_output(['rustc', '-Vv'], text=True),
                  rustflags=os.getenv('RUSTFLAGS', ''), cache='SHA-256 read then preload, no cache flush')
    try:
        for data, (path, expected) in FILES.items():
            if not path.is_file():
                report['status'] = 'SKIP_MISSING_INPUT'
                raise FileNotFoundError(path)
            report['inputs'][data] = dict(path=str(path), sha256=sha(path))
            if report['inputs'][data]['sha256'] != expected:
                raise ValueError(f'{data} checksum mismatch')
        binaries = {side: build(folder, side, report) for side in 'AB'}
        digests = {}
        for pair in range(args.pairs + 1):
            for data, (path, _) in FILES.items():
                for side in ('AB' if pair == 0 or pair % 2 else 'BA'):
                    rows = measure(folder, binaries[side], data, path, pair, side, args, report)
                    for key, row in rows.items():
                        workload = (data, key.split('/')[-1])
                        if digests.setdefault(workload, row['digest']) != row['digest']:
                            raise ValueError(f'Ordered result mismatch at {key}, pair {pair}, side {side}')
                        if pair:
                            values = report['measurements'].setdefault(key, {'A': [], 'B': []})
                            values[side].append(row['us'])
        passed = summarize(folder, report, args.quick)
        report['status'] = 'QUICK' if args.quick else ('PASS' if passed else 'MISS')
        return int(not passed and not args.quick)
    except Exception as error:
        report['error'] = str(error)
        print(report['status'], error, file=sys.stderr)
        return 2
    finally:
        (folder / 'report.json').write_text(json.dumps(report, indent=2, allow_nan=False) + '\n')


if __name__ == '__main__':
    sys.exit(main())
