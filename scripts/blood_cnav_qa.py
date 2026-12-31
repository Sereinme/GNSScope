#!/usr/bin/env python3
"""Check unaided real-IF tracking on the file clock, including a one-sample tail.

With --reference, consume the immutable output of check-cnav-tuning.py and
compare the same recordings against both Rune exports. Otherwise reconstruct
the two inputs from the LabSat 4 Int8 IQ sources, one at a time.
"""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

from blood_qa import DATA, ROOT, require, table


def check(binary, folder, band, reference):
    fifth = band == 'l5'
    rate = 61_380_000 if fifth else 20_460_000
    stride = rate // 1000 * 140
    total = 23 * stride + 1
    rows = None
    if reference:
        source = reference / (band + '-converted')
        iq = source / 'offline.bin'
        csv = source / 'parallel/epochs.csv'
        require(csv.read_bytes() == (source / 'serial/epochs.csv').read_bytes(), 'Rune reference mismatch')
        rows = list(table(csv))
        require(len(rows) == 24, 'Rune reference coverage')
    else:
        iq = folder / 'converted.bin'
        convert = runpy.run_path(str(ROOT / 'scripts/check-cnav-tuning.py'))['real_if']
        convert(DATA / 'labsat4' / f'File_{band.upper()}.dat', iq, rate, fifth)
    require(iq.stat().st_size == 2*total, 'Unexpected Int16 input length')

    def call(*args, threads=4):
        return subprocess.check_output([binary, *args], env=dict(os.environ, BLOOD_THREADS=str(threads)), timeout=180)

    cfg = json.loads(call('--preset', band, iq, '--layout', 'real16', '--prns', '28', '--width', '500',
                          '--budget', '7', '--profile', '--interval-ms', '140', '--rate', str(rate),
                          '--if', str((-1 if fifth else 1) * rate // 4)))
    cfg.update(aiding=False, mean_doppler=True, tracking_cn0=15, cn0_window=7, confirm=5,
               loss=2 if fifth else 1, min_lock=.4 if fifth else .65, raim=False, hatch=True, kalman=True,
               profile_radius=2 if fifth else 1.5, profile_step=1/3 if fifth else .05)
    output = None
    for search, track, chunk in [(True, True, 80), (False, False, 37), (True, False, 59), (False, True, 17)]:
        cfg.update(parallel=search, parallel_tracking=track, chunk_ms=chunk)
        path = folder / f'config-{chunk}.json'
        path.write_text(json.dumps(cfg))
        result = call('--jsonl', '--config', path, threads=4 if search or track else 1)
        if output is None:
            output = result
        require(result == output, (band, 'read boundary or worker mode', chunk))

    epochs = list(map(json.loads, output.splitlines()))
    require([e['sample'] for e in epochs] == [i*stride for i in range(1, 24)] + [total], 'file clock')
    require([e['locks'] for e in epochs] == [int(not fifth)] + [1]*23, 'lock continuity')
    require([m['kind'] for e in epochs for m in e['events']] == ['Acquired', 'Locked'], 'tracking segment')
    require(epochs[-1]['iq']['samples'] == 1 and not epochs[-1]['spectrum'], 'tail borrowed IQ')
    require(all(len(e['spectrum']) == 256 for e in epochs[:-1]), 'spectrum coverage')
    part = 'pilot' if fifth else 'data'
    require(epochs[-1]['rows'][0][part] == epochs[-2]['rows'][0][part], 'tail lost the last measured profile')
    symbols = [s for e in epochs for s in e['symbols']]
    require(len(symbols) == (319 if fifth else 160) and not epochs[-1]['symbols'], 'symbol coverage')
    require(all(s['segment'] == 1 and s['key'] == dict(part='I5' if fifth else 'Cm', prn=28)
                and s['index'] == (17+10*i if fifth else 1+i) for i, s in enumerate(symbols)), 'symbol identity')
    errors = []
    for i, e in enumerate(epochs):
        row, = e['rows']
        require(e['total'] == total and row['prn'] == 28 and not e['ranges'] and not e['frames']
                and not row['used'] and not e['candidates']['selected'], 'spurious solution')
        arm = row[part]
        if rows:
            ref = rows[i]
            require(int(ref['sample']) == e['sample'] and bool(ref['prn']) == bool(e['locks']), 'reference epoch')
        if not e['locks']:
            require(not arm['reading'] and not arm['profile'], 'premature Q5 reading')
            continue
        v = arm['reading']
        require(arm['segment'] == 1 and arm['state'] == row['pilot']['state'] == 'Locked'
                and v['end'] <= e['sample'] and 45 <= v['cn0'] <= 60, 'weak or unconfirmed reading')
        profile = [math.hypot(z['i'], z['q']) for z in arm['profile']]
        require(len(profile) == (13 if fifth else 61) and arm['profile_step'] == cfg['profile_step']
                and max(profile) > 0 and all(map(math.isfinite, profile)), 'profile coverage')
        if rows:
            soft = row['data']['reading']['prompt']['i'] if fifth else row['cm']['soft']
            require(ref['prn'] == '28' and ref['q5_locked' if fifth else 'cm_locked'] == 'true'
                    and int(ref['nh20_at_prompt' if fifth else 'cl_phase']) == row['pilot']['reading']['secondary']
                    and float(ref['i5_soft' if fifth else 'soft'])*soft > 0, 'secondary phase or symbol polarity')
            taps = list(map(float, ref['profile_magnitude'].split()))
            require(len(taps) == len(profile) and abs(taps.index(max(taps))-profile.index(max(profile))) <= 1,
                    'correlator peak moved more than one tap')
            errors.append([abs(v['origin']-float(ref['symbol_sample'])), abs(row['doppler']-float(ref['doppler_hz'])),
                           abs(v['cn0']-float(ref['cn0_dbhz']))])
    report = dict(band=band, samples=total, epochs=len(epochs), symbols=len(symbols), modes=4,
                  sha256=hashlib.sha256(output).hexdigest())
    if errors:
        # Rune uses a polyphase filter. Blood works directly at the file rate.
        edge, freq, cn0 = map(max, zip(*errors))
        require(edge < 1 and freq < .3 and cn0 < 2, (band, edge, freq, cn0))
        report.update(compared=len(errors), max_edge_samples=edge, max_doppler_hz=freq, max_cn0_db=cn0)
    print(json.dumps(report, allow_nan=False), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/gnsscope-blood')
    parser.add_argument('--reference', type=Path, help='Rune cnav-tuning output directory')
    args = parser.parse_args()
    parent = ROOT / 'target/qa'
    parent.mkdir(exist_ok=True, parents=True)
    for band in ('l2c', 'l5'):
        with tempfile.TemporaryDirectory(dir=parent, prefix='blood-cnav-') as folder:
            check(args.binary, Path(folder), band, args.reference)
