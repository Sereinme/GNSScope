#!/usr/bin/env python3
"""Compare standalone receivers on the same IQ, without a database or charts.

Run under gnsscope-storage on an otherwise idle macOS or Linux machine. The
reference adapter links the workspace's locked gnss-core. All timings include
process startup, IQ conversion, tracking and PVT. Use blood_qa.py separately
for bit, carrier, geometry, truth and thread-determinism checks. Set
GNSSCOPE_BENCH_TRACE=1 for a diagnostic run to see LNAV frame arrivals
and changes in the Rust PVT input count before the first fix.
"""

import argparse
from dataclasses import replace
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile
import time

from blood_qa import CASES, DATA, ROOT, require


WORKLOADS = ('cttc', 'l1ca-sky', 's4', 'l5-strict', 'l1c-motion', 'sjtu')


def reference(out):
    artifacts = subprocess.check_output([
        'cargo', 'build', '--offline', '--release', '--locked', '-p', 'gnss-core',
        '--message-format=json-render-diagnostics'], cwd=ROOT, text=True)
    paths, core = set(), None
    for item in map(json.loads, artifacts.splitlines()):
        for name in item.get('filenames', []):
            file = Path(name)
            paths.add(file.parent)
            if item.get('target', {}).get('name') == 'gnss_core' and file.suffix == '.rlib':
                core = file
    require(core, 'missing gnss_core release library')
    # Include proc-macro directories as well as the linked .rlibs. New Cargo
    # layouts can have a different output directory for every dependency.
    subprocess.run(['rustc', '--edition=2024', '-O', '--extern', f'gnss_core={core}',
                    *(f'-Ldependency={d}' for d in sorted(paths)),
                    ROOT/'scripts/blood_reference.rs', '-o', out], check=True, cwd=ROOT)
    return out


def setup(name, options, work, rust):
    case = CASES[name]
    if name in ('s4', 'l5-strict'):
        # Public Rust CNAV APIs accept either a single PRN or the entire bank.
        case = replace(case, prns='*')
    iq = DATA/case.path
    cfg = json.loads(subprocess.check_output([options.binary, '--preset', *case.args()[1:]]))
    cfg['duration_ms'] = options.duration_ms
    require(not cfg['grid_width'] and not cfg['profile'] and not cfg['spectrum'], 'diagnostics enabled')
    if case.family == 'L1CA':
        cfg.update(resolve_ms=True, chunk_ms=20)
    if name == 'cttc':
        nav = iq.with_name('brdc0940.13n')
        require(nav.is_file(), 'missing CTTC navigation')
        cfg.update(nav_file=str(nav), reference_week=None, min_cn0=0.0, min_lock=0.0,
                   confirm=1, cold_ms=1, hatch=False, kalman=False)
    config = work / f'{name}.json'
    config.write_text(json.dumps(cfg))
    samples = iq.stat().st_size // (4 if name == 'cttc' else 2)
    if options.duration_ms:
        samples = min(samples, options.duration_ms * (case.rate // 1000))
    return (dict(rust=[rust, name, iq, str(options.duration_ms), case.prns],
                 blood=[options.binary, '--summary', '--config', config]), samples, case, cfg)


def measure(command, env, work):
    with tempfile.TemporaryFile(dir=work) as out:
        before = time.monotonic()
        with subprocess.Popen(command, env=env, stdout=out) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
        elapsed = time.monotonic() - before
        require(not proc.returncode, (command[0], proc.returncode))
        out.seek(0)
        counts = json.load(out)
    return counts, dict(seconds=round(elapsed, 6), cpu_s=round(usage.ru_utime+usage.ru_stime, 6),
                        rss_bytes=usage.ru_maxrss*(1 if sys.platform == 'darwin' else 1024))


def run(options, work):
    rust = options.reference or reference(work/'gnsscope-rust')
    env = dict(os.environ, BLOOD_THREADS=str(options.threads), RAYON_NUM_THREADS=str(options.threads))
    env.pop('GNSSCOPE_RINEX_NAV', None)
    identity = {name: hashlib.sha256(binary.read_bytes()).hexdigest()
                for name, binary in [('rust', rust), ('blood', options.binary)]}
    for name in options.cases or WORKLOADS:
        commands, samples, case, cfg = setup(name, options, work, rust)
        summaries = {}
        trials = {k: [] for k in commands}
        for repeat in range(options.rounds + options.warmup):
            for key in list(commands)[::1 if repeat%2 == 0 else -1]:
                counts, timing = measure(commands[key], env, work)
                require(counts['samples'] == samples, (key, name, counts, samples))
                # The original C/A callback fires only on emitted PVT results.
                # It cannot be interpreted as the count of all publications.
                if key == 'rust' and case.family == 'L1CA':
                    counts['pvt_outputs'] = counts.pop('epochs')
                if counts['first_fix_sample'] is not None:
                    require(0 < counts['first_fix_sample'] <= samples, counts)
                    counts['first_fix_s'] = counts['first_fix_sample'] / case.rate
                require(counts == summaries.setdefault(key, counts), (key, name, 'changed summary'))
                require((counts['fixes'] == 0) == (counts['first_fix_sample'] is None), counts)
                if name == 'l5-strict':
                    require(not counts['fixes'], 'strict rejected health produced a fix')
                elif options.duration_ms == 0:
                    require(counts['fixes'], (key, name, 'no fixes'))
                if repeat >= options.warmup:
                    trials[key].append(timing)
        if case.family != 'L1CA' and not options.duration_ms:
            for metric in ('epochs', 'fixes', 'first_fix_sample'):
                require(summaries['blood'][metric] == summaries['rust'][metric], (name, metric, summaries))
        medians = {key: statistics.median(t['seconds'] for t in times) for key, times in trials.items()}
        print(json.dumps(dict(case=name, samples=samples, threads=options.threads, rounds=options.rounds,
                              iq=case.path, rate_hz=case.rate, prns=case.prns, interval_ms=cfg['interval_ms'],
                              platform=platform.system(), machine=platform.machine(),
                              warmup=options.warmup, binary_sha256=identity, results=summaries, trials=trials,
                              median_s=medians, speedup=medians['rust']/medians['blood']), allow_nan=False), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cases', nargs='*', metavar='WORKLOAD', help=', '.join(WORKLOADS))
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--reference', type=Path, help='Previously built blood_reference adapter')
    parser.add_argument('--threads', type=int, default=4)
    parser.add_argument('--rounds', type=int, default=3)
    parser.add_argument('--warmup', type=int, default=1)
    parser.add_argument('--duration-ms', type=int, default=0)
    args = parser.parse_args()
    if not set(args.cases) <= set(WORKLOADS):
        parser.error('Unknown workload')
    if min(args.rounds, args.threads) < 1 or min(args.warmup, args.duration_ms) < 0:
        parser.error('Invalid workload parameters')
    if not hasattr(os, 'wait4'):
        parser.error('Resource measurement requires macOS or Linux')
    parent = ROOT/'target/qa'
    parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-benchmark-') as tmp:
        run(args, Path(tmp))


if __name__ == '__main__':
    main()
