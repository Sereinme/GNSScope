#!/usr/bin/env python3
"""Paired #34 supplement. Use a fresh --out or --analyze to recheck saved measurements."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from dataclasses import replace
from pathlib import Path

import l5_pfa as p

REV = '40342fecb02a20c3a66d66ffdf40dc0455ec8803'
LEVELS = (0, 34, 36, 40)
LENGTHS = (12, 6, 18)


def streams():
    for c in LEVELS:
        for i in range(16 if c else 32):
            seed = p.trial_seed('INT34', str(c), i)
            hz = 500 * p.draw_int(seed, 3, -9, 9 - i % 2) + 250 * (i % 2)
            sources = [p.Source(p.rand_prn(seed, 1), p.amp_for_cn0(c),
                                p.rand_interior_delay(seed, 2), hz, p.rand_nh(seed, 4))] if c else []
            yield p.Trial('INT34', str(c), seed, 'proc', 32, 200, None, sources,
                          {'kind': 'single' if c else 'noise'})


def plan_text(ms, trials):
    probes = [replace(t, kind='pcps', ms=ms, prns=[t.sources[0].prn])
              for t in trials if t.sources]
    return p.plan_text(trials + probes)


def measure(src, trials, out):
    # Never patch the checkout. The 12 ms build uses the original archive verbatim.
    archive = subprocess.check_output(['git', 'archive', REV, 'Cargo.toml', 'Cargo.lock', 'crates'])
    subprocess.run(['tar', '-xf', '-', '-C', src], input=archive, check=True)
    search = src / 'crates/gnss-core/src/l5/search.rs'
    driver = src / 'crates/gnss-core/examples/l5_pfa.rs'
    original = search.read_text()
    assert original.count('12 * MS') == 3 and driver.read_text().count('t.ms.min(12)') == 1
    for ms in LENGTHS:
        if ms != 12:
            search.write_text(original.replace('12 * MS', f'{ms} * MS'))
        if ms > 12:
            driver.write_text(driver.read_text().replace('t.ms.min(12)', f't.ms.min({ms})'))
        target = src / 'target'  # never reuse a variant binary on a later run
        subprocess.run(['cargo', 'build', '--release', '--locked', '--offline', '-j', '2',
                        '-p', 'gnss-core', '--example', 'l5_pfa', '--target-dir', target],
                       cwd=src, check=True)
        binary = target / 'release/examples/l5_pfa'
        plan = out / f'{ms}.plan'
        plan.write_text(plan_text(ms, trials))
        subprocess.run([binary, 'batch', plan, out / f'{ms}.jsonl'], check=True,
                       env=dict(os.environ, RAYON_NUM_THREADS='2'))


def score(ms, trials, out):
    assert (out / f'{ms}.plan').read_text() == plan_text(ms, trials)
    rows = [json.loads(line) for line in (out / f'{ms}.jsonl').read_text().splitlines()]
    assert len(rows) == 128 and all(r['id'] == i for i, r in enumerate(rows))
    probes = iter(rows[len(trials):])
    for t, r in zip(trials, rows):
        assert (r['kind'], r['ms'], r['noise'], r['samples']) == ('proc', 200, 32, 200 * p.MS)
        ev = p.evaluate(t, r)
        ratios = {int(k): v for k, (n, v) in r['searches'].items() if n == 1}
        assert set(ratios) == set(range(1, 33))
        floor = max(p.NOMINATION, p.RELATIVE_FLOOR * max(ratios.values()))
        assert min(abs(v - floor) for v in ratios.values()) > 1e-9  # JSON rounding
        target = t.sources[0].prn if t.sources else None
        result = dict(level=int(t.stratum), seed=t.seed,
                      absent_nom=sum(v >= floor for k, v in ratios.items() if k != target),
                      absent_lock=ev['false_locks_absent'])
        if target:
            probe = next(probes)
            assert (probe['seed'], probe['kind'], probe['ms'], probe['noise']) == (t.seed, 'pcps', ms, 32)
            peak, = probe['peaks']
            assert peak['prn'] == target and peak['ratio'] == ratios[target]
            det, = p.evaluate(replace(t, kind='pcps', ms=ms, prns=[target]), probe)['detections']
            lock, = ev['detections']
            nominated = peak['ratio'] >= floor
            result.update(nominated=nominated, hit=nominated and det['delay_ok'] and det['freq_ok'],
                          lock=lock['lock_present'], matched=lock['matched'], retained=lock['retained'],
                          samples=det['delay_err'], hz=abs(det['freq_err']),
                          lock_samples=lock['lock_delay_err'], prompt_samples=lock['prompt_delay_err'],
                          lock_hz=abs(lock['doppler_err']) if lock['matched'] else None)
        yield result


def summarize(rows):
    for c in LEVELS:
        group = [r for r in rows if r['level'] == c]
        stats = {'n': len(group), 'absent_prn_sweeps': len(group) * (31 if c else 32)}
        for k in ('absent_nom', 'absent_lock'):
            stats[k] = sum(r[k] for r in group)
            stats['any_' + k] = p.rate_block(sum(r[k] > 0 for r in group), len(group))
        if c:
            for k in ('nominated', 'hit', 'lock', 'matched', 'retained'):
                stats[k] = p.rate_block(sum(r[k] for r in group), len(group))
            for k in ('samples', 'hz', 'lock_samples', 'prompt_samples', 'lock_hz'):
                gate = 'hit' if k in ('samples', 'hz') else 'matched'
                stats[k] = p.dist_stats([r[k] for r in group if r[gate]])
        yield stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, default=Path('target/l5-integration'))
    parser.add_argument('--analyze', action='store_true')
    args = parser.parse_args()
    if not __debug__:
        parser.error('Paired checks require Python assertions')
    out = args.out.absolute()
    if out != out.resolve() or (args.analyze and not out.is_dir()) or (not args.analyze and out.exists()):
        parser.error('Choose a new output directory, or an existing directory with --analyze. Avoid symlinks.')
    assert (p.NOMINATION, p.RELATIVE_FLOOR, p.DELAY_TOL_SAMPLES,
            p.PCPS_FREQ_TOL_HZ, p.LOCK_FREQ_TOL_HZ) == (3.4, 0.01, 3, 250, 100)
    trials = list(streams())
    digest = hashlib.sha256(p.plan_text(trials).encode()).hexdigest()
    assert digest == '7af74fa945c692bb9989b21c36fcbc74768f6c3e05c88f1022a590a6fa20b0da'
    seeds = {t.seed for t in trials}
    assert len(seeds) == 80 and seeds.isdisjoint(t.seed for b in p.build_trials().values() for t in b)
    if not args.analyze:
        out.mkdir(parents=True)
        with tempfile.TemporaryDirectory(dir=out) as src:
            measure(Path(src), trials, out)
    summary = {}
    for ms in LENGTHS:
        rows = list(score(ms, trials, out))
        levels = dict(zip(LEVELS, summarize(rows)))
        summary[ms] = dict(rows=rows, levels=levels)
        if ms != 12:
            for c in LEVELS[1:]:
                pairs = [(r, b) for r, b in zip(rows, summary[12]['rows']) if r['level'] == c]
                for key in ('hit', 'matched'):
                    levels[c][key]['gained'] = sum(r[key] and not b[key] for r, b in pairs)
                    levels[c][key]['lost'] = sum(b[key] and not r[key] for r, b in pairs)
        print(ms, 'ms', p.digest_file(out / f'{ms}.jsonl'))
    report = out / 'summary.json'
    text = json.dumps(summary, indent=2) + '\n'
    if args.analyze and report.exists():
        if json.loads(report.read_bytes()) != json.loads(text):
            raise SystemExit('Recomputed summary changed. Existing evidence was preserved.')
    else:
        with report.open('x') as f:
            f.write(text)


if __name__ == '__main__':
    main()
