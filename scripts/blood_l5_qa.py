#!/usr/bin/env python3
"""Independent Q5/I5 injection, interference cancellation and negative controls."""

import argparse
import csv
from dataclasses import dataclass, replace
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

import numpy as np

from blood_iq import ADVANCE, NH10 as I5_SIGNS, NH20 as Q5_SIGNS, l5_code
from blood_qa import ROOT, require


MS = 30_690
RF = 1_176_450_000
NH10 = np.array(I5_SIGNS)
NH20 = np.array(Q5_SIGNS)


@lru_cache(None)
def primary(advance):
    return np.array(l5_code(advance))


@dataclass(frozen=True)
class Source:
    prn: int
    amplitude: float
    delay: int
    hz: float
    nh: int
    wrong_nh: bool = False
    until: int = 1000
    data: bool = True


def simulate(path, sources, noise=5, length=240):
    rng = np.random.default_rng(130479)
    with path.open('xb') as f:
        for at in range(0, length, 8):
            n = np.arange(at*MS, min(at+8, length)*MS)
            samples = np.zeros(n.shape, dtype=np.complex128)
            for s in sources:
                if at >= s.until:
                    continue
                # Sample the transmitted clock, including its code-rate Doppler.
                clock = np.rint((n-s.delay)*(1+s.hz/RF)).astype(np.int64)
                index, chip = np.divmod(clock, MS)
                chip //= 3
                index += s.nh
                seq = NH10 if s.wrong_nh else NH20
                data, pilot = map(primary, ADVANCE[s.prn])
                z = 1j * pilot[chip] * seq[index % len(seq)]
                if s.data:
                    z += data[chip] * NH10[index % 10] * np.where((index // 10) % 3 == 1, -1, 1)
                samples += s.amplitude * z * np.exp(2j*np.pi*(s.hz*n/(1000*MS)+.071)) * (n < s.until*MS)
            iq = samples.view(np.float64)
            if noise:
                iq += rng.uniform(-noise, noise, len(iq))
            require(np.max(np.abs(iq)) <= 127, 'fixture clips')
            np.rint(iq).astype('i1').tofile(f)


def boundaries(binary, root, strong, weak, deterministic):
    env = dict(os.environ, BLOOD_THREADS='4')

    def receive(path, *options):
        args = [binary, '--jsonl', 'L5', path, '--no-grid', '--interval-ms', '20', *map(str, options)]
        out = subprocess.check_output(args, env=env, timeout=180)
        if deterministic:
            check = subprocess.check_output([*args, '--chunk-ms', '17', '--serial'],
                                            env=dict(env, BLOOD_THREADS='1'), timeout=180)
            require(check == out, ('scheduling', path.name, options))
        return list(map(json.loads, out.splitlines()))

    short = root/'end.iq'
    simulate(short, [strong, weak], length=200)
    # A full PCPS dwell alone may report a peak but must not publish a lock.
    # The last primary includes the measured lag. Only a complete set of
    # three later, independent NH20 windows may unlock a masked satellite.
    cases = [(11, set()), (12, set()), (120, set()), (121, {3}), (183, {3}), (184, {3, 28}), (200, {3, 28})]
    for duration, expected in cases:
        epochs = receive(short, '--prns', '3,28', '--duration-ms', duration)
        last = epochs[-1]
        require(last['sample'] == last['total'] == duration*MS, ('end', duration))
        require(all(not any(e[key] for key in ('events', 'symbols', 'peaks', 'locks')) for e in epochs[:-1]),
                ('premature decision', duration))
        require(len(last['peaks']) == (0 if duration < 12 else 2), ('tail PCPS', duration))
        require({p['key']['prn'] for p in last['peaks'] if p['detected']} == expected, ('tail acquisition', duration))
        require({r['prn'] for r in last['rows'] if r['pilot']['state'] == 'Locked'} == expected, ('tail lock', duration))
        require(all(x['sample'] == min(185, duration)*MS for x in last['events']), ('decision edge', duration))

    # A receiver with no tracks can sweep each second. The first search
    # after a loss is immediate on that clock even with a long retry timer.
    data = root/'return.iq'
    with data.open('xb') as out:
        for second in (1, 2):
            out.seek(2*MS*1000*second)
            out.write(short.read_bytes())
    epochs = receive(data, '--prns', '3,28', '--budget', 1, '--retry-ms', 4000)
    scans = [(p['sample']//MS, p['key']['prn'], p['detected']) for e in epochs for p in e['peaks']]
    require(scans == [(0, 3, False), (1000, 28, True), (2000, 3, True)], ('empty receiver', scans))
    epochs = receive(data, '--prns', '3', '--retry-ms', 4000)
    arcs = [(a['kind'], a['segment']) for e in epochs for a in e['events'] if a['kind'] in ('Locked', 'Loss', 'Recovered')]
    require(arcs == [('Locked', 1), ('Loss', 1), ('Recovered', 2)], ('recovery', arcs))
    data.unlink()
    # While a strong signal remains, an unseen satellite waits for the
    # configured absolute blind sweep even if the scan budget was exhausted.
    with data.open('xb') as out:
        for _ in range(6):
            out.write(short.read_bytes())
    epochs = receive(data, '--prns', '3,28', '--budget', 1)
    require(sum(len(e['peaks']) for e in epochs) == 1 and epochs[-1]['locks'] == 1, 'blind sweep while tracked')
    epochs = receive(data, '--prns', '3,28', '--budget', 1, '--cold-ms', 1000)
    require(sum(len(e['peaks']) for e in epochs) == 2 and epochs[-1]['locks'] == 2, 'configured sweep skipped')
    print(json.dumps(dict(boundaries=len(cases), schedules=4, deterministic=deterministic)), flush=True)


def exercise(binary, root, deterministic):
    strong = Source(3, 56, 4560, 0, 7)
    weak = Source(28, 3, 14229, 0, 15)
    cases = [
        ('only', [weak], '3,7,28', {28}),
        ('cochannel', [strong, weak], '3,7,28', {3, 28}),
        ('single', [strong, weak], '28', {28}),
        ('offset', [strong, replace(weak, hz=-500)], '3,7,28', {3, 28}),
        ('separated', [strong, replace(weak, hz=2500)], '3,7,28', {3, 28}),
        ('unselected', [strong], '7,28', set()),
        ('weak_stops', [strong, replace(weak, until=122)], '3,7,28', {3}),
        ('wrong_code', [replace(weak, wrong_nh=True, data=False)], '28', set()),
        ('half_bin', [replace(weak, hz=-1250)], '3,7,28', {28}),
        ('noise', [], '*', set()),
        ('silence', [], '28', set()),
    ]
    env = dict(os.environ, BLOOD_THREADS='4')
    summary = []
    for name, sources, prns, expected in cases:
        path = root / (name+'.iq')
        simulate(path, sources, noise=0 if name in ('silence', 'unselected') else 5)
        digest = hashlib.sha256(path.read_bytes()).digest()
        base = ['L5', path, '--prns', prns, '--interval-ms', '200']
        options = [*base, '--no-grid']
        out = subprocess.check_output([binary, '--jsonl', *options], env=env, timeout=180)
        if deterministic or name == 'cochannel':
            serial = subprocess.check_output([binary, '--jsonl', *options, '--chunk-ms', '17', '--serial'],
                                             env=dict(env, BLOOD_THREADS='1'), timeout=180)
            require(serial == out, (name, 'changed with worker count or chunk size'))
        first, final = map(json.loads, out.splitlines())
        peaks = {p['key']['prn']: p for p in first['peaks']}
        locked = {r['prn'] for r in final['rows'] if r['pilot'] and r['pilot']['state'] == 'Locked'}
        admitted = {k for k,p in peaks.items() if p['detected']}
        require(set(peaks) == (set(range(1, 33)) if prns == '*' else set(map(int, prns.split(',')))), name)
        require(locked == admitted == expected,
                (name, locked, admitted, [(k, round(p['ratio'], 2), p['refined'], p['secondary']) for k,p in peaks.items()]))
        for e in (first, final):
            require(e['policy'] == 'Strict' and not e['ranges'] and not e['candidates']['selected'], name)
            require(all(not r['used'] and r['health'] is None and r['l1_healthy'] is None for r in e['rows']), name)
        for s in sources:
            if s.prn not in expected:
                continue
            p = peaks[s.prn]
            recovered = p['cancelled_source'] is not None
            lag = p['recovered_lag'] if recovered else p['lag']
            require(abs(lag-s.delay) <= 3 and abs(p['refined']-s.hz) <= 10 and p['secondary'] == s.nh,
                    (name, 'incorrect lock', lag, p['refined'], p['secondary']))
            if s.prn == 28 and len(sources) == 2:
                require(p['cancelled_source'] == 3 and p['recovered_ratio'] > p['ratio'], (name, 'no cancellation', p))
            else:
                require(not recovered, (name, 'unexpected cancellation'))
            r = next(r for r in final['rows'] if r['prn'] == s.prn)
            require(r['status'] == 'AwaitingMt10' and r['pilot']['reading']['secondary'] == s.nh, name)
        if name == 'cochannel':
            original = peaks[28]
            db = root/'l5.sqlite3'
            subprocess.run([binary, '--run', db, *options], env=env, stdout=subprocess.DEVNULL, check=True, timeout=180)
            csv_path = root/'peaks.csv'
            subprocess.run([binary, '--export', db, '1', 'acquisition', csv_path], check=True, timeout=30)
            with csv_path.open() as f:
                row = next(r for r in csv.DictReader(f) if r['satellite'] == 'G28')
            require(int(row['lag_samples']) == original['lag'] and int(row['recovered_lag_samples']) == original['recovered_lag']
                    and float(row['recovered_ratio']) == original['recovered_ratio'] and row['cancelled_source'] == '3', name)
        if name == 'single':
            require(peaks[28] == original, 'selecting a single satellite defeated interference checks')
        if name in ('cochannel', 'single', 'unselected'):
            # All 32 codes contribute to the floor even when only G28 can
            # acquire. Enabling plots must change only the diagnostic arrays.
            plotted = subprocess.check_output([binary, '--jsonl', *base], env=env, timeout=180)
            frames = list(map(json.loads, plotted.splitlines()))
            for frame in frames:
                require(frame['spectrum'], (name, 'missing spectrum'))
                frame['spectrum'] = []
                for peak in frame['peaks']:
                    require(peak['columns'] == 128 and len(peak['grid']) == 128*peak['rows'] and
                            len(peak['slice']) == 65, (name, 'incomplete PCPS grid', peak['key']))
                    peak.update(grid=[], slice=[], columns=0)
            require(frames == [first, final], (name, 'plotting changed interference checks or tracking'))
        require(digest == hashlib.sha256(path.read_bytes()).digest(), 'changed IQ')
        path.unlink()
        summary.append(dict(case=name, locked=sorted(locked), recovered=[k for k,p in peaks.items() if p['cancelled_source']]))
        print(json.dumps(summary[-1]), flush=True)
    boundaries(binary, root, strong, weak, deterministic)
    print(json.dumps(dict(cases=len(summary), matched=sum(len(s['locked']) for s in summary),
                          recovered=sum(len(s['recovered']) for s in summary), deterministic=deterministic)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--determinism', action='store_true')
    args = parser.parse_args()
    parent = ROOT / 'target/qa'
    parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-l5-') as work:
        exercise(args.binary.resolve(), Path(work), args.determinism)
