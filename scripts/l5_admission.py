#!/usr/bin/env python3
"""Replay the L5 admission controls and compare paired spectral orientations."""
import argparse
import csv
import json
import os
import subprocess
from dataclasses import replace
from pathlib import Path

import l5_pfa as plan
from qa_common import fresh_directory


def batch(binary, trials, stem):
    text = stem.with_suffix('.plan')
    with text.open('x') as f:
        f.write(plan.plan_text(trials))
    out = stem.with_suffix('.jsonl')
    subprocess.run([binary, 'batch', text, out], check=True,
                   env=dict(os.environ, RAYON_NUM_THREADS='2'))
    return read(out, trials)


def read(path, trials):
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    if len(rows) != len(trials):
        raise ValueError(f'{path} expected {len(trials)} trials, found {len(rows)}')
    for i, (trial, row) in enumerate(zip(trials, rows)):
        if (row['id'], row['seed'], row['kind']) != (i, trial.seed, trial.kind):
            raise ValueError(f'{path} trial {i} does not match the registered plan')
    return rows


def check(trial, row):
    target = trial.sources[0]
    wrong = target.nhseq == 'nh10'
    expected = [] if wrong else [target.prn]
    if (row['retained'] != expected or row['losses'] or
            any([e['prn'] for e in row[key]] != expected for key in ('locks', 'prompts')) or
            (not wrong and not plan.evaluate(trial, row)['detections'][0]['matched'])):
        raise ValueError(f'admission regression at seed {trial.seed}: {row}')


def paired(binary, out, h):
    # Change only carrier rotation and/or the pilot sign before rotation.
    # The original source, including physical code rate, is otherwise immutable.
    trials = []
    for original in h[272:280]:
        for mode in ('normal', 'carrier_invert', 'pilot_invert', 'conjugate'):
            s = replace(original.sources[0], pol=mode)
            trials += [replace(original, sources=[s], kind='pcps', ms=12, prns=[s.prn]),
                       replace(original, sources=[s])]
    rows = batch(binary, trials, out / 'paired')
    with (out / 'paired.csv').open('x', newline='') as file:
        writer = csv.writer(file, lineterminator='\n')
        writer.writerow(['H_id', 'seed', 'prn', 'transform', 'physical_hz', 'peak_hz',
                         'peak_delay', 'ratio', 'lock_sample', 'first_hz', 'loss_sample', 'held'])
        for i in range(0, len(rows), 2):
            trial, peak, stream = trials[i], rows[i]['peaks'][0], rows[i+1]
            s = trial.sources[0]
            def get(key, field):
                return next((e[field] for e in stream[key] if e['prn'] == s.prn), None)
            writer.writerow([272+i//8, trial.seed, s.prn, s.pol, s.hz, peak['hz'], peak['delay'],
                             peak['ratio'], get('locks', 'sample'), get('prompts', 'first_doppler'),
                             get('losses', 'sample'), int(s.prn in stream['retained'])])


def compare(old, new, trials):
    streams = 0
    differences = []
    for block, cases in trials.items():
        before, after = [read(p / 'raw' / f'{block}.jsonl', cases) for p in (old, new)]
        for i, (trial, baseline, result) in enumerate(zip(cases, before, after)):
            if trial.kind == 'pcps':
                if baseline != result:
                    raise ValueError(f'PCPS changed at {block}/{i}')
                continue
            streams += 1
            valid = {s.prn for s in trial.sources if s.nhseq == 'nh20'}
            for key in ('locks', 'losses', 'prompts'):
                baseline[key] = [event for event in baseline[key] if event['prn'] in valid]
            baseline['retained'] = [prn for prn in baseline['retained'] if prn in valid]
            if result != baseline:
                differences.append((block, i, trial.seed, [k for k in result if result[k] != baseline[k]]))
    print(f'Checked {streams} streams. Unexpected changes: {len(differences)}')
    if differences:
        raise ValueError(differences)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/release/examples/l5_pfa'))
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--compare', nargs=2, type=Path, metavar=('BASELINE', 'CANDIDATE'))
    args = parser.parse_args()
    args.out = fresh_directory(args.out)
    trials = plan.build_trials()
    controls = [trials['C'][559], trials['F'][277], *trials['G']]
    rows = batch(args.binary, controls, args.out / 'controls')
    for trial, row in zip(controls, rows):
        check(trial, row)
    print(f'{len(rows)} admission controls passed')
    paired(args.binary, args.out, trials['H'])
    if args.compare:
        compare(*args.compare, trials)


if __name__ == '__main__':
    main()
