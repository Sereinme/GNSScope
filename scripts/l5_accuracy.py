"""Audit GPS-L5 workbench rows against archived CNAV and optional independent references.

Pass the desktop directory from check-l5-workbench.py. Both reference tables use
the absolute complex sample index of each publication, including the short tail.
Reference columns and units are documented in docs/validation/0.8.4/l5.md.
"""
import argparse
import csv
import hashlib
import json
import math
import statistics as stats
from collections import Counter, defaultdict
from itertools import groupby
from pathlib import Path

FS = 30_690_000
STEP = FS // 5
C = 299_792_458
POSITION = ('x_m', 'y_m', 'z_m')
VELOCITY = ('vx_mps', 'vy_mps', 'vz_mps')
POLICIES = ('strict', 'research', 'l1_reference')
COMMON = ('sample', 'epoch', 'status', 'gps_week', 'gps_sow', 'receiver_week', 'receiver_sow',
          'n_sats', *POSITION, *VELOCITY)


def check(condition, message):
    if not condition:
        raise ValueError(message)


def number(value):
    result = float(value)
    check(math.isfinite(result), f'non-finite value {value}')
    return result


def gps(pair):
    week, sow = int(pair[0]), number(pair[1])
    check(0 <= week < 8192 and 0 <= sow < 604800, 'invalid GPS time')
    return week, sow


def elapsed(a, b):
    """Subtract (full GPS week, SOW) pairs before converting to small intervals."""
    wa, ta = gps(a)
    wb, tb = gps(b)
    return (wa-wb)*604800 + (ta-tb)


def table(path):
    with path.open(newline='', encoding='utf-8-sig') as f:
        reader = csv.DictReader(f, strict=True)
        check(reader.fieldnames and len(set(reader.fieldnames)) == len(reader.fieldnames), f'bad header {path}')
        for row in reader:
            check(None not in row and None not in row.values(), f'ragged row {path}:{reader.line_num}')
            yield row


def keyed(path, keys, elapsed_only=False):
    result = {}
    for r in table(path):
        if elapsed_only:
            sample = number(r['elapsed_s']) * FS
            check(sample >= 0 and abs(sample-round(sample)) < .001, 'reference off sample grid')
            if round(sample) % STEP:
                continue
            r['sample'] = round(sample)
        key = tuple(int(r[k]) for k in keys)
        check(key not in result, f'duplicate reference {key}')
        result[key] = r
    check(result, f'empty reference {path}')
    return result


def message_index(path):
    events = {}
    for prn, group in json.loads(path.read_text()).items():
        for event in group:
            bits = event['bits']
            check(len(bits) == 300 and set(bits) <= {'0', '1'} and bits.startswith('10001011'), 'bad CNAV page')
            crc = int(bits, 2)
            while crc.bit_length() > 24:
                crc ^= 0x1864CFB << (crc.bit_length()-25)
            key = (event['published'], int(prn))
            check(crc == 0 and int(bits[8:14], 2) == int(prn) == event['prn']
                  and int(bits[14:20], 2) == event['type'] and int(bits[20:37], 2)*6 == event['next_tow_s']
                  and key not in events, f'CNAV CRC, identity or duplicate at {key}')
            events[key] = event
    return events


def statistics(errors):
    return {key: dict(n=len(v), rms=math.sqrt(math.fsum(x*x for x in v)/len(v)),
                      max_abs=max(map(abs, v))) for key, v in errors.items() if v}


def channel(row, health, reference, truth_time, errors, policy='strict', l1=''):
    key = (row['sample'], row['prn'])
    check(row['q5_locked'] == 'true' and row['l5_healthy'] == health and row['used'] in ('true', 'false')
          and row['ephemeris'] in ('true', 'false'), f'bad Q5, health or use flags at {key}')
    qualified = bool(row['pseudorange_m'])
    used = row['used'] == 'true'
    if 'l1_healthy' in row:
        check(row['l1_healthy'] == l1, f'bad L1 health at {key}')
    reason = ('awaiting_mt10' if not health else
              'unhealthy_mt10' if policy == 'strict' and health == 'false' else
              'unhealthy_l1_mt10' if policy == 'l1_reference' and l1 != 'true' else
              'missing_or_stale_cei' if row['ephemeris'] == 'false' else
              'available' if qualified else 'quality_or_time')
    check(row['range_status'] == reason and qualified == (reason == 'available') and (not used or qualified),
          f'inconsistent ranging at {key}')
    check(bool(row['code_week']) == bool(row['code_sow']) == bool(health), f'missing or premature code at {key}')
    code = gps((row['code_week'], row['code_sow'])) if health else None
    doppler = number(row['doppler_hz'])
    check(bool(row['residual_m']) == used and (not row['residual_mps'] or (used and row['vx_mps'])),
          f'inconsistent PVT residual at {key}')
    for field in ('residual_m', 'residual_mps'):
        if row[field]:
            number(row[field])
    if reason in ('awaiting_mt10', 'unhealthy_mt10', 'unhealthy_l1_mt10'):
        check(row['ephemeris'] == 'false', f'ephemeris without admitted MT10 at {key}')
    if qualified:
        rx = row['receiver_week'], row['receiver_sow']
        flight = elapsed(rx, code)
        measured = number(row['pseudorange_m'])
        check(.025 <= flight < .15 and abs(measured-C*flight) < .001 and number(row['cn0_dbhz']) >= 25
              and number(row['q5_coherence']) >= .3, f'bad Q5 quality or range at {key}')
    if reference is not None:
        flags = health, row['ephemeris'], str(qualified).lower(), row['used']
        check(flags == tuple(reference[k] for k in ('health', 'ephemeris', 'qualified', 'used')),
              f'reference flag mismatch at {key}')
        errors['doppler_hz'].append(doppler - number(reference['doppler_hz']))
        if health:
            errors['code_ns'].append(elapsed(code, (reference['code_week'], reference['code_sow']))*1e9)
        if qualified:
            # Remove the common file clock using independent receive time, never the fitted WLS bias.
            errors['range_m'].append(measured-C*elapsed(rx, truth_time)-number(reference['pseudorange_m']))
    return qualified, used


def relative_channels(block, refs, residuals, totals):
    """Compare a generator's elapsed-only truth without inventing a GPS time origin."""
    delays, ranges = {}, {}
    for row in block:
        if not row['prn']:
            continue
        prn = int(row['prn'])
        ref = refs.get((int(row['sample']), prn))
        if ref is None:
            totals['missing_channel_truth'] += 1
            continue
        residuals[prn]['doppler_hz'].append(number(row['doppler_hz']) - number(ref['expected_doppler_hz']))
        delay = number(ref['signal_delay_s'])
        expected = number(ref['expected_pseudorange_m'])
        check(abs(C*delay-expected) < .001, 'inconsistent propagation delay and range')
        if row['code_week']:
            code = gps((row['code_week'], row['code_sow']))
            if not delays:
                origin = code
            delays[prn] = (elapsed(code, origin) + delay)*1e9
        if row['pseudorange_m']:
            ranges[prn] = number(row['pseudorange_m']) - expected
    for metric, values in [('relative_code_ns', delays), ('relative_range_m', ranges)]:
        if len(values) >= 2:
            common = stats.median(values.values())
            for prn, value in values.items():
                residuals[prn][metric].append(value-common)


def audit(desktop, truth=None, observables=None, elapsed_only=False, policy='strict'):
    check(policy in POLICIES, 'unknown health policy')
    check((truth is None) == (observables is None), 'supply both reference tables or neither')
    check(not elapsed_only or truth, 'elapsed mode requires both reference tables')
    positions = keyed(truth, ('sample',), elapsed_only) if truth else {}
    refs = keyed(observables, ('sample', 'prn'), elapsed_only) if observables else {}
    frames = message_index(desktop/'frames.json')
    states, counts, totals = {}, defaultdict(Counter), Counter()
    residuals = defaultdict(lambda: defaultdict(list))
    errors = defaultdict(list)
    first = None
    previous = 0
    rows = table(desktop/'l5/epochs.csv')
    for i, (sample, group) in enumerate(groupby(rows, key=lambda r: int(r['sample'])), 1):
        block = list(group)
        head = block[0]
        check(previous == (i-1)*STEP < sample <= i*STEP and int(head['epoch']) == i, f'schedule at {i}')
        previous = sample
        check(elapsed_only or not truth or (sample,) in positions, f'missing reference epoch {sample}')
        expected = positions.pop((sample,), None)
        truth_time = gps((expected['week'], expected['sow'])) if expected and not elapsed_only else None
        seen = set()
        ranges = used = velocity_used = 0
        for row in block:
            check(row['signal'] == 'GPS-L5' and all(row[k] == head[k] for k in COMMON), f'group at {sample}')
            if policy != 'strict' or {'l5_health_policy', 'l1_healthy', 'research_only'}.intersection(row):
                check(row.get('l5_health_policy') == policy and 'l1_healthy' in row
                      and row.get('research_only') == str(policy != 'strict').lower(), f'health policy at {sample}')
            if not row['prn']:
                check(len(block) == 1 and row['range_status'] == 'no_lock' and not row['used']
                      and not row['pseudorange_m'] and not row.get('l5_healthy') and not row.get('l1_healthy'),
                      f'invalid empty epoch {sample}')
                totals['no_lock'] += 1
                continue
            prn = int(row['prn'])
            check(1 <= prn <= 32 and prn not in seen, f'duplicate or invalid PRN at {sample}')
            seen.add(prn)
            key = sample, prn
            segment = int(row['segment'])
            if prn not in states or states[prn][0] != segment:
                states[prn] = segment, 0, '', ''
            _, n, health, l1 = states[prn]
            event = frames.pop(key, None)
            c = counts[prn]
            if event:
                check(int(row['message_type']) == event['type'] and int(row['next_tow_s']) == event['next_tow_s']
                      and number(row['frame_start_sample']) == event['start'], f'frame publication at {key}')
                n += 1
                c['frames'] += 1
                if event['type'] == 10:
                    health = 'true' if event['bits'][53] == '0' else 'false'
                    l1 = 'true' if event['bits'][51] == '0' else 'false'
                    c['mt10_healthy' if health == 'true' else 'mt10_unhealthy'] += 1
            states[prn] = segment, n, health, l1
            check(n == int(row['frames']), f'frame count at {key}')
            check(elapsed_only or not observables or key in refs, f'missing reference channel {key}')
            ref = refs.pop(key) if observables and not elapsed_only else None
            available, contributes = channel(row, health, ref, truth_time, residuals[prn], policy, l1)
            c[row['range_status']] += 1
            c['code_times'] += bool(health)
            c['used'] += contributes
            c['velocity_used'] += bool(row['residual_mps'])
            c['locked'] += 1
            ranges += available
            used += contributes
            velocity_used += bool(row['residual_mps'])
        check(head['status'] in ('fix', 'tracking', 'cnav', 'insufficient', 'rejected'), f'bad status at {sample}')
        fix = head['status'] == 'fix'
        check(used == int(head['n_sats'] or 0) and (used >= 4 if fix else used == 0)
              and (ranges >= 4) == (head['status'] in ('fix', 'rejected')), f'PVT admission at {sample}')
        check(all(bool(head[k]) == fix for k in (*POSITION, 'gps_week', 'gps_sow')), f'fix fields at {sample}')
        speed = bool(head['vx_mps'])
        check(all(bool(head[k]) == speed for k in VELOCITY) and (not speed or fix), f'velocity at {sample}')
        check(velocity_used >= 4 if speed else not velocity_used, f'velocity contributors at {sample}')
        if fix:
            for key in (*POSITION, *VELOCITY):
                if head[key]:
                    number(head[key])
            gps((head['gps_week'], head['gps_sow']))
        totals.update(epochs=1, eligible=int(ranges >= 4), fixes=int(fix), velocities=int(speed),
                      qualified_ranges=ranges, used=used)
        if fix and first is None:
            first = sample/FS
        if elapsed_only:
            relative_channels(block, refs, residuals, totals)
            if fix and not expected:
                totals['missing_fix_truth'] += 1
        if expected and fix:
            for metric, fields in [('position_m', POSITION), ('velocity_mps', VELOCITY)]:
                if fields == VELOCITY and not speed:
                    continue
                columns = ['ecef_'+k if elapsed_only else k.split('_')[0] for k in fields]
                errors[metric].append(math.dist([number(head[k]) for k in fields],
                                                [number(expected[k]) for k in columns]))
            if truth_time:
                errors['time_ns'].append(elapsed((head['gps_week'], head['gps_sow']), truth_time)*1e9)
    if elapsed_only:
        check(any(s.get('doppler_hz') for s in residuals.values()) and
              (not totals['fixes'] or errors['position_m']), 'no matching elapsed reference')
    check(previous and not frames and (elapsed_only or not (refs or positions)),
          'empty input, unmatched reference or unpublished frame')
    manifest = desktop.parent/'summary.json'
    if manifest.is_file():
        metadata = json.loads(manifest.read_text())
        if 'l5' in metadata.get('inputs', {}):
            check(metadata['inputs']['l5']['bytes'] == previous*2, 'truncated or oversized workbench export')
    satellites = {}
    for sv, c in sorted(counts.items()):
        satellites[f'G{sv:02}'] = dict(counts=c, errors=statistics(residuals[sv]))
        for k, values in residuals[sv].items():
            errors[k].extend(values)
    files = [desktop/'l5/epochs.csv', desktop/'frames.json', truth, observables]
    digests = {}
    for path in filter(None, files):
        digest = hashlib.sha256()
        with path.open('rb') as f:
            for chunk in iter(lambda: f.read(1 << 20), b''):
                digest.update(chunk)
        digests[str(path)] = digest.hexdigest()
    return dict(duration_s=previous/FS, first_fix_s=first, counts=totals, per_prn=satellites,
                l5_health_policy=policy, research_only=policy != 'strict',
                fix_fraction=totals['fixes']/totals['epochs'],
                eligible_fix_fraction=totals['fixes']/totals['eligible'] if totals['eligible'] else None,
                reference='elapsed_only' if elapsed_only else 'supplied' if truth else 'unavailable',
                errors=statistics(errors), inputs=digests)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('desktop', type=Path)
    parser.add_argument('--truth', type=Path)
    parser.add_argument('--observables', type=Path)
    parser.add_argument('--policy', choices=POLICIES, default='strict', help='Require this archived L5 health policy')
    parser.add_argument('--elapsed-only', action='store_true',
                        help='GPSWaveformGenerator elapsed_s tables, relative code and range only')
    parser.add_argument('--out', type=Path, required=True, help='new JSON file')
    args = parser.parse_args()
    report = audit(args.desktop, args.truth, args.observables, args.elapsed_only, args.policy)
    with args.out.open('x') as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write('\n')
    print(args.out, report['counts'], report['errors'])
