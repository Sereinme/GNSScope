#!/usr/bin/env python3
"""Exercise GNSScope Blood directly from recorded IQ without writing to the fixture tree."""

import argparse
import bisect
from collections import Counter, defaultdict
from contextlib import closing, contextmanager
import csv
from dataclasses import dataclass, replace
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import runpy
import sqlite3
import statistics
import subprocess
import sys
import time

from qa_common import FGI_L1C


ROOT = Path(__file__).resolve().parents[1]
DATA = Path(os.environ.get('GNSSCOPE_BLOOD_DATA', ROOT / 'data'))
CTTC = '2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN'
L2 = '3,10,25,26,28,29,31,32'
L5 = '3,10,25,26,28,32'
SIM = '2,10,12,23,25,28,31,32'
LIGHT = 299_792_458.0


@dataclass(frozen=True)
class Case:
    family: str
    path: str
    rate: int
    prns: str
    options: str = ''

    def args(self):
        return ['--jsonl', self.family, str(DATA / self.path), '--rate', str(self.rate),
                '--prns', self.prns, '--no-grid', *self.options.split()]


CASES = {
    'cttc': Case('L1CA', f'{CTTC}/{CTTC}.dat', 4000000, '1,11,17,20,32',
                 '--layout iq16 --position 41.2747,1.9875,60 --week 1734 --interval-ms 100 --budget 5'),
    'l1ca-sky': Case('L1CA', 'labsat4/File_L1C(A).dat', 10230000, '*'),
    'l1ca-motion': Case('L1CA', 'l1ca/motion/five.LS4', 5000000, '*', '--threshold 15 --budget 32 --cold-ms 300000 --week 2190 --raw'),
    'l1ca-filtered': Case('L1CA', 'l1ca/motion/five.dat', 5000000, '*', '--week 2190'),
    'l2c-packed': Case('L2C', 'gps_sim/GPS_L2C_STATIC_200S_10P23MSPS_IQ8.LS4', 10230000, SIM),
    'l5-packed': Case('L5', 'gps_sim/GPS_L5_STATIC_200S_30P69MSPS_IQ8.LS4', 30690000, SIM),
    's4': Case('L2C', 'labsat4/File_L2C.dat', 10230000, L2),
    'l1c-motion': Case('L1C', 'l1c/motion/l1c.iq', 6250000, L2, '--if 95625 --width 4500'),
    'l1c-sky': Case('L1C', 'labsat4/File_L1C(A).dat', 10230000, '28', '--width 1500'),
    'skydel': Case('L1C', 'l1c/skydelL1band_290923.iq', 25000000, '4,5,9,11,12,18,20,25,26,28,29,31'),
    'sjtu': Case('B1I', 'b1i/sjtu/b1i.iq', 6250000, '1,2,3,4,5,6,7,8,9,13'),
    'finland': Case('B1I', 'b1i/finland/b1i.iq', 6500000, '7,9,10,11,13,14', '--width 6000'),
    'rollover': Case('B1I', 'b1i/rollover/b1i.iq', 5000000, '6,7,8,9,10,11,13,14', '--if -170375'),
    **{f'texcup{n}': Case('L2C', f'l2c/texcup/rx{n}/l2c.dat', 10230000, '1,4,7,8,9,17,30') for n in (0, 1)},
    **{f'l5-{policy}': Case('L5', 'labsat4/File_L5.dat', 30690000, L5, f'--policy {policy}')
       for policy in ('strict', 'research', 'l1_reference')},
    **{f'l5-{kind}': Case('L5', f'l5/{kind}/File_L5.dat', 30690000, '1,2,3,4,5,6')
       for kind in ('static', 'dynamic', 'sustained')},
}


def require(value, message):
    if not value:
        raise ValueError(message)


def inputs(name, case):
    """List the files consumed by both the receiver and its independent checks."""
    iq = DATA / case.path
    yield iq
    if iq.suffix == '.LS4':
        yield iq.with_suffix('.ini')
        yield iq.with_suffix('.dat')
    if name in ('l1ca-motion', 'l1ca-filtered'):
        yield iq.with_name('circle.csv')
        yield iq.with_name('five.csv')
    elif name.endswith('-packed'):
        yield iq.with_suffix('.truth.csv')
    elif name in ('s4', 'l1c-motion'):
        base = DATA / 'reference/s4'
        for prn in map(int, L2.split(',')):
            yield base / f'G{prn:02}_frames.csv'
            if name == 's4':
                yield base / f'G{prn:02}_track.csv'
        if name == 's4':
            yield from (base / file for file in ('ephemeris.json', 'positions.csv', 'observations.csv'))
        else:
            yield base / 'manifest.sha256'
    elif name == 'skydel':
        yield from (iq.with_name(file) for file in FGI_L1C if file != iq.name)
    elif case.family == 'B1I':
        yield iq.parent / 'results/epochs.csv'
        yield iq.parent / 'results/frames.csv'
    elif name.startswith('texcup'):
        yield from (iq.with_name(file+'.csv') for file in ('symbols', 'carrier', 'observations', 'epochs'))
        yield DATA / 'l2c/texcup/reference/truth.csv'
    elif case.family == 'L5':
        if 'labsat4/' in case.path:
            yield DATA / 'reference/s1/I5_cnav.csv'
        else:
            yield iq.parent / 'validation/truth.csv'
            yield iq.parent / 'results/frames.json'


def preflight(name, case, binary):
    missing = [str(p) for p in (binary, *inputs(name, case)) if not p.is_file()]
    if name in ('s4', 'l1c-motion', 'skydel', 'texcup0', 'texcup1'):
        packages = ['numpy'] if name.startswith('texcup') else ['numpy', 'scipy']
        missing.extend(package for package in packages if importlib.util.find_spec(package) is None)
    require(not missing, 'missing ' + ', '.join(missing))


@contextmanager
def db_session(path, *, uri=False):
    # The SQLite context manager handles transactions only. Release the
    # Windows file handle before relaunching the app or removing a fixture.
    with closing(sqlite3.connect(path, uri=uri)) as conn, conn:
        yield conn


def table(path):
    with path.open(encoding='utf-8', newline='') as f:
        yield from csv.DictReader(f)


def xyz(record, prefix='', suffix=''):
    return [float(record[prefix + k + suffix]) for k in 'xyz']


def rms(values):
    return math.sqrt(statistics.fmean(x*x for x in values))


def run(binary, case, extra, threads):
    command = [str(binary), *case.args(), *extra]
    digest = hashlib.sha256()
    last = 0
    started = time.monotonic()
    epochs = []
    with subprocess.Popen(command, stdout=subprocess.PIPE, env={**os.environ, 'BLOOD_THREADS': str(threads)}) as p:
        try:
            for line in p.stdout:
                digest.update(line)
                e = json.loads(line)
                require(last < e['sample'] <= e['total'], 'sample order')
                last = e['sample']
                rows = e['rows']
                require([r['prn'] for r in rows] == sorted({r['prn'] for r in rows}), 'duplicate or unordered satellites')
                require(all(ev['sample'] <= last for ev in e['events']), 'event after epoch')
                require(all(f['origin'] < f['end'] <= last for f in e['frames']), 'frame outside epoch')
                require(all(not r['used'] or r['range'] is not None and r['status'] == 'Available' for r in rows), 'range admission')
                require(e['ranges'] == sum(r['range'] is not None for r in rows) == sum(r['status'] == 'Available' for r in rows), 'qualified count')
                require(e['nav_global']['ephemerides'] == sum(r['orbit'] is not None for r in rows), 'orbit count')
                candidates = e['candidates']
                e['fix'] = candidates.get((candidates['selected'] or '').lower())
                require(sum(r['used'] for r in rows) == (e['fix'] or {}).get('count', 0), 'inconsistent geometry')
                if e['fix']:
                    require(all(math.isfinite(v) for v in xyz(e['fix']['ecef'])), 'nonfinite solution')
                    require(e.get('pvt_due') is not False, 'unscheduled solution')
                # The original bytes, including all soft symbols and plots, are in the digest.
                if not extra and case.path.startswith('l2c/texcup/'):
                    e['cm_symbols'] = e['symbols']
                e['symbols'] = len(e['symbols'])
                epochs.append(e)
        except BaseException:
            p.kill()
            raise
        require(p.wait() == 0, f'receiver exited with {p.returncode}')
    require(epochs and last == epochs[-1]['total'], 'incomplete stream')
    return epochs, digest.hexdigest(), round(time.monotonic() - started, 3)


# IS-GPS-200, table 20-XIV. Work in transmitted bit order, independently
# of the receiver's word representation, parity masks and phase decisions.
PARITY = (
    (29, 1, 2, 3, 5, 6, 10, 11, 12, 13, 14, 17, 18, 20, 23),
    (30, 2, 3, 4, 6, 7, 11, 12, 13, 14, 15, 18, 19, 21, 24),
    (29, 1, 3, 4, 5, 7, 8, 12, 13, 14, 15, 16, 19, 20, 22),
    (30, 2, 4, 5, 6, 8, 9, 13, 14, 15, 16, 17, 20, 21, 23),
    (30, 1, 3, 5, 6, 7, 9, 10, 14, 15, 16, 17, 18, 21, 22, 24),
    (29, 3, 5, 6, 8, 9, 10, 11, 13, 15, 19, 22, 23, 24),
)


def lnav(frame, rate):
    raw = frame['bits']
    require(len(raw) == 300 and raw[:8] in ('10001011', '01110100'), 'LNAV preamble')
    require(abs((frame['end']-frame['origin'])/rate-6) < 0.0001, 'LNAV measured edges')
    inv = int(raw[0] == '0')
    prev = [0]*30
    words = []
    for offset in range(0, 300, 30):
        word = [int(bit)^inv for bit in raw[offset:offset+30]]
        data = [v ^ prev[-1] for v in word[:24]]
        expected = [(prev[first-1]+sum(data[k-1] for k in taps)) % 2 for first, *taps in PARITY]
        require(word[24:] == expected, ('LNAV parity', offset, frame['key']))
        if offset in (30, 270):
            require(word[-2:] == [0, 0], 'nonzero LNAV parity history')
        prev = word
        words.append(''.join(map(str, data)))
    m = frame['message']
    tow = int(words[1][:17], 2)*6
    subframe = int(words[1][19:22], 2)
    require((tow, subframe, inv) == (m['anchor']['tow'], m['id'], m['inverted']), 'LNAV HOW or polarity')
    require(tow % 30 == subframe*6 % 30, 'subframe sequence')
    if subframe == 1:
        require(int(words[2][:10], 2) == m['week'] and (int(words[2][16:22], 2) == 0) == m['healthy'], 'LNAV week or health')
    return words


def l1ca(name, case, epochs, frames, fixes):
    decoded = [(frame, lnav(frame, case.rate)) for frame in frames]
    require(all(e['sample'] % case.rate == 0 for e in fixes), 'fractional final L1 C/A fix')
    require(epochs[-1]['pvt_due'] is False and not epochs[-1]['ranges'], 'short tail')
    expected = {3, 10, 16, 25, 26, 28, 29, 31, 32} if name == 'l1ca-sky' else {5, 13, 18, 23, 24}
    acquired = [p for e in epochs for p in e['peaks'] if p['detected']]
    require(len(acquired) == len(expected) and {p['key']['prn'] for p in acquired if p['distinct']} == expected,
            'C/A admission lost a satellite or tracked cross-correlation')
    require(all(r['prn'] in expected for e in epochs for r in e['rows'] if r['range'] is not None), 'spurious observation')
    if name == 'l1ca-sky':
        satellites = expected
        require(len(epochs) == 110 and len(frames) == 153 and len(fixes) == 81, 'LabSat L1 C/A coverage')
        require(all(e['short_week'] == 387 and e['gps'] is None and not e['week_conflict'] for e in fixes), 'unsupported full week')
        require([e['sample']//case.rate for e in fixes] == list(range(29, 110)), 'LabSat cold start')
        first = fixes[0]
        require({r['prn'] for r in first['rows'] if r['used']} == satellites, 'LabSat geometry')
        for prn in satellites:
            group = [(f, w) for f, w in decoded if f['key']['prn'] == prn]
            require([f['message']['anchor']['tow'] for f, _ in group] == list(range(115950, 116052, 6)), 'LNAV continuity')
            require([f['message']['id'] for f, _ in group[:4]] == [5, 1, 2, 3], 'first available CEI set')
            require(all(f['end'] <= first['sample'] for f, _ in group[1:4]), 'future ephemeris')
            one, two, three = [w for _, w in group[1:4]]
            orbit = next(r['orbit'] for r in first['rows'] if r['prn'] == prn)
            require(one[7][:8] == two[2][:8] == three[9][:8] and int(two[2][:8], 2) == orbit['iode'], 'IODE at first fix')
            require(int(two[7][16:]+two[8], 2)/2**19 == orbit['sqrt_a'], 'semi-major axis at first fix')
        return dict(parity_words=10*len(frames), first_orbits=len(satellites))

    with (DATA/'l1ca/motion/circle.csv').open() as f:
        motion = [list(map(float, r[1:])) for r in csv.reader(f)]
    with (DATA/'l1ca/motion/five.csv').open() as f:
        ranges = {(int(r[0])-1, int(r[1])): (float(r[4]), float(r[5])) for r in csv.reader(f)}
    require(len(motion) == 3000 and len(ranges) == 14995, 'motion truth coverage')
    def tx(prn, sec):
        i = int(sec*10)
        a, b = ranges[i, prn]
        return 518400+sec-(a+(sec*10-i)*(b-a))/LIGHT

    require([e['sample']//case.rate for e in fixes] == list(range(37, 300)), 'motion cold start')
    require(len(frames) == 240 and len(epochs) == 300, 'motion frame count')
    require({f['key']['prn'] for f in frames} == {5, 13, 18, 23, 24}, 'spurious LNAV on an absent PRN')
    how, travel, pos, velocity, clock = [], [], [], [], []
    for f in frames:
        sec = f['origin']/case.rate
        how.append(abs(tx(f['key']['prn'], sec)-(f['message']['anchor']['tow']-6))*1e9)
    for e in fixes:
        sec = e['sample']//case.rate
        i = sec*10
        require(e['gps']['week'] == 2190 and e['short_week'] == 142 and e['fix']['count'] == 5, 'motion week or geometry')
        require(e['candidates']['selected'] == ('Raw' if name == 'l1ca-motion' else 'Kalman'), 'candidate selection')
        v = [(x-y)*5 for x, y in zip(motion[i+1], motion[i-1])]
        velocity.append(math.dist(v, xyz(e['fix']['velocity']['ecef'])))
        pos.append(math.dist(motion[i], xyz(e['fix']['ecef'])))
        clock.append(abs(e['gps']['tow']-518400-sec)*1e9)
        travel.extend(abs(tx(r['prn'], sec)-r['tx'])*1e9 for r in e['rows'] if r['range'] is not None)
    result = dict(parity_words=10*len(frames), max_frame_ns=max(how), max_tx_ns=max(travel), max_position_m=max(pos),
                  max_velocity_mps=max(velocity), max_clock_ns=max(clock))
    require(len(travel) == len(fixes)*5 and max(how) < 150 and max(travel) < 100, ('LNAV timing', result))
    require(max(pos) < 12 and max(velocity) < .5 and max(clock) < 50, ('motion accuracy', result))
    return result


def packed(case, epochs, frames, fixes):
    truth = xyz(next(table((DATA/case.path).with_suffix('.truth.csv'))), 'ecef_', '_m')
    l5 = case.family == 'L5'
    require((len(epochs), len(frames), len(fixes)) == ((1000, 256, 790) if l5 else (1000, 120, 700)), 'packed coverage')
    require(all(e['gps']['week'] == 2393 and e['fix']['count'] == e['ranges'] == 8 for e in fixes), 'packed geometry')
    require(Counter(f['key']['prn'] for f in frames) == {int(k): 32 if l5 else 15 for k in SIM.split(',')}, 'packed frames')
    require(all(e['policy'] == 'Strict' and not e['research_only'] for e in epochs), 'packed policy')
    pos = [math.dist(xyz(e['fix']['ecef']), truth) for e in fixes]
    vel = [math.hypot(*xyz(e['fix']['velocity']['ecef'])) for e in fixes]
    require(max(pos) < (0.6 if l5 else 1.6) and max(vel) < .2, ('packed truth', max(pos), max(vel)))
    return dict(mean_position_m=statistics.fmean(pos), max_position_m=max(pos), max_speed_mps=max(vel))


def compare_bits(actual, expected, sample_field):
    found = {(f['key']['prn'], f['message']['anchor']['tow']): f for f in actual}
    require(len(found) == len(actual) and found.keys() == expected.keys(), 'missing, extra or duplicate frames')
    require(all(found[k]['bits'] == r['bits'] for k, r in expected.items()), 'navigation bit mismatch')
    maximum = max(abs(found[k]['origin'] - float(r[sample_field])) for k, r in expected.items())
    require(maximum < 2, f'frame origin error {maximum} samples')
    return dict(bits=len(found)*300, max_start_samples=maximum)


def s4(epochs, frames):
    import numpy as np
    from s4_reference_compare import channels, doppler_at, velocity

    base = DATA / 'reference/s4'
    sv = json.loads((base / 'ephemeris.json').read_text())['sv']
    expected = {(int(name[1:]), int(r['next_tow_s'])): r for name in sv for r in table(base / f'{name}_frames.csv')}
    report = compare_bits(frames, expected, 'sample')
    require(len(frames) == 64, 'S4 expected 64 frames')
    require(all(r['pilot'] and r['pilot']['reading'] for e in epochs for r in e['rows']), 'missing CL segment')
    fields = dict(week='week', toe='toe_s', toc='toc_s', a_dot='a_dot_mps', ecc='e', dn='dn',
                  dn_dot='dn_dot', m0='m0', omega='omega', node='node', node_dot='node_rate',
                  i0='i0', i_dot='idot', cis='cis', cic='cic', crs='crs_m', crc='crc_m', cus='cus',
                  cuc='cuc', af0='af0_s', af1='af1', af2='af2', tgd='tgd_s', isc='isc_l2c_s')
    for row in next(e['rows'] for e in epochs if e['fix']):
        eph = sv[f"G{row['prn']:02}"]
        orbit = row['orbit']
        for key, field in fields.items():
            require(math.isclose(orbit[key], eph[field], rel_tol=1e-12, abs_tol=1e-22), f'{field} differs')
        require(abs(orbit['sqrt_a']**2 - eph['a0_m']) < 1e-6, 'semi-major axis')
    at = {e['sample']: e for e in epochs}
    pos, travel, ranges, speeds, drift, frequencies = [], [], [], [], [], []
    bank = channels(base)
    tracks = {name: np.array([float(r['doppler_hz']) for r in table(base/f'{name}_track.csv')]) for name in bank}
    observations = {}
    for row in table(base/'observations.csv'):
        if (row['method'], row['atmosphere']) == ('fractional', '1'):
            observations.setdefault(int(row['sample']), []).append(dict(sv=row['sv'], sv_tow_s=float(row['sv_tow_s'])))
    for r in table(base / 'positions.csv'):
        if (r['method'], r['atmosphere']) == ('fractional', '1'):
            sample = int(r['file_s'])*10230000
            current = at[sample]
            location = np.array(xyz(r, suffix='_m'))
            pos.append(math.dist(xyz(current['fix']['ecef']), location))
            hz = {name: doppler_at(samples, tracks[name], sample) for name, (_, samples) in bank.items()}
            expected = velocity(observations[sample], bank, location, hz)
            actual = current['fix']['velocity']
            speeds.append(math.dist(xyz(actual['ecef']), expected[:3]))
            drift.append(abs(actual['drift']*LIGHT-expected[3]))
            frequencies.extend(abs(row['doppler']-hz[f"G{row['prn']:02}"]) for row in current['rows'])
    for r in table(base / 'observations.csv'):
        if (r['method'], r['atmosphere']) != ('fractional', '1'):
            continue
        e = at[int(r['sample'])]
        row = next(v for v in e['rows'] if v['prn'] == int(r['sv'][1:]))
        travel.append(abs(row['tx'] - float(r['sv_tow_s'])) * LIGHT)
        # Undo the difference of common time origins before comparing ranges.
        ranges.append(abs(row['range'] - (e['receiver_tow']-float(r['tag_s']))*LIGHT - float(r['raw_m'])))
    require(len(pos) == 66 and len(travel) == 528, 'S4 observation coverage')
    require(max(pos) < 25 and max(travel) < 30 and max(ranges) < 30, 'S4 fractional-code comparison')
    require(max(speeds) < 2 and max(drift) < 1 and max(frequencies) < 10, ('S4 Doppler', max(speeds), max(drift), max(frequencies)))
    return dict(**report, ephemeris_fields=(len(fields)+1)*len(sv), compared_ranges=len(travel),
                max_position_difference_m=max(pos), max_tx_difference_m=max(travel), max_range_difference_m=max(ranges),
                max_velocity_difference_mps=max(speeds), max_drift_difference_mps=max(drift), max_doppler_difference_hz=max(frequencies))


def texcup_tracking(case, epochs):
    """Compare each consecutive arc separately, including CM windows held for confirmation."""
    from l2c_texcup import cm_publications

    base = (DATA / case.path).parent
    published, pending = cm_publications(table(base/'symbols.csv'), len(epochs))
    actual = defaultdict(list)
    seen = set()
    for e in epochs:
        for s in e['cm_symbols']:
            prn = s['key']['prn']
            key = (prn, s['segment'])
            require(s['key']['part'] == 'Cm' and s['index'] == len(actual[key])+1, ('CM ordering', key))
            actual[key].append(s)
            if s['index'] == 3:
                seen.add(key)
        for s in e['cm_symbols']:
            require((s['key']['prn'], s['segment']) in seen, 'published an unconfirmed CM trial')
        for r in e['rows']:
            key = (e['sample'], r['prn'])
            locked = r['data']['state'] == 'Locked'
            require(locked == ('cm' in r), ('CM availability', key))
            if key in pending:
                require(not locked and r['range'] is None and not r['used'], ('premature admission', key))
            if locked:
                segment, start = published[key]
                require(r['cm']['segment'] == segment+1 and abs(r['cm']['origin']-start) <= 1e-6,
                        ('CM epoch', key))
    arcs = len(actual)
    require(len(seen) == arcs, 'unconfirmed terminal arc')
    count = carrier_count = 0
    position = Counter()
    errors = Counter()
    pilots = iter(table(base/'carrier.csv'))
    for row in table(base/'symbols.csv'):
        key = (int(row['prn']), int(row['segment'])+1)
        s = actual[key][position[key]]
        position[key] += 1
        count += 1
        q = s['cm']
        for field, value in [('sample', s['origin']), ('soft', s['soft']), ('doppler_hz', q['hz']),
                             ('cn0_dbhz', q['cn0']), ('ratio', q['ratio'])]:
            errors[field] = max(errors[field], abs(value-float(row[field])))
        cl = q['cl']
        require(bool(cl) == (row['cl_locked'] == 'true'), ('CL lock', key, position[key]))
        if cl:
            ref = next(pilots, None)
            require(ref and (row['prn'], row['segment'], row['sample']) == (ref['prn'], ref['segment'], ref['sample']),
                    ('CL identity', key, position[key]))
            require(cl['phase'] == int(row['cl_phase']), ('CL segment', key, position[key]))
            for field in ('center_sample', 'origin_sample', 'cycles', 'split_hz'):
                errors[field] = max(errors[field], abs(cl[field]-float(ref[field])))
            carrier_count += 1
    require(next(pilots, None) is None and sum(map(len, actual.values())) == count, 'CM or CL record count')
    for field, limit in dict(sample=1e-6, soft=1e-6, doppler_hz=1e-6, cn0_dbhz=.00051, ratio=.003,
                             center_sample=0, origin_sample=0, cycles=1e-6, split_hz=1e-6).items():
        require(errors[field] <= limit, ('TEX-CUP', field, errors[field]))
    rows = {(e['sample'], r['prn']): r for e in epochs for r in e['rows']}
    for ref in table(base/'observations.csv'):
        key = int(ref['sample']), int(ref['prn'])
        r = rows[key]
        # The older lane 0 table includes the first unconfirmed symbol of 17 arcs.
        if key not in pending:
            require((ref['cm'] == 'true') == ('cm' in r), ('CM status', key))
        require((ref['cl'] == 'true') == bool((r['pilot'] or {}).get('state') == 'Locked'), ('CL status', key))
        require((ref['pseudorange_m'] not in ('', 'NaN')) == (r['range'] is not None), ('qualification', key))
        require((ref['used'] == 'true') == r['used'], ('used', key))
    require(epochs[-1]['decoded'] == sum(len(e['frames']) for e in epochs), 'CM frame count reset on loss')
    return dict(arcs=arcs, withheld=len(pending), cl_prompts=carrier_count, max_tracking_delta=dict(errors))


def texcup(case, fixes):
    reference = {int(r['sample']): r for r in table((DATA / case.path).with_name('epochs.csv')) if r['status'] == 'fix'}
    require([e['sample'] for e in fixes] == list(reference), 'TEX-CUP fix availability')
    delta = [math.dist(xyz(e['fix']['ecef']), xyz(reference[e['sample']], suffix='_m')) for e in fixes]
    require(max(delta) < 5, 'TEX-CUP baseline distance')
    truth = list(table(DATA / 'l2c/texcup/reference/truth.csv'))
    times = [float(r['gps_sow']) for r in truth]
    pos, vel = [], []
    for e in fixes:
        t = e['gps']['tow']
        j = bisect.bisect_right(times, t)
        require(0 < j < len(times) and 0 < times[j]-times[j-1] <= 1.001, 'TEX-CUP truth gap')
        require(int(truth[j]['gps_week']) == e['gps']['week'] == int(truth[j-1]['gps_week']), 'TEX-CUP week')
        fraction = (t-times[j-1])/(times[j]-times[j-1])
        for dest, prefix, suffix, actual in [(pos, '', '_m', e['fix']), (vel, 'v', '_mps', e['fix']['velocity'])]:
            a, b = (xyz(truth[k], prefix, suffix) for k in (j-1, j))
            dest.append(math.dist(xyz(actual['ecef']), [x+(y-x)*fraction for x, y in zip(a, b)]))
    return dict(max_baseline_m=max(delta), position_rmse_m=rms(pos), velocity_rmse_mps=rms(vel))


def l5_truth(case, epochs, frames):
    base = (DATA / case.path).parent
    truth = list(table(base / 'validation/truth.csv'))
    expected = {(int(sv), r['next_tow_s']): r for sv, records in json.loads((base / 'results/frames.json').read_text()).items() for r in records}
    report = compare_bits(frames, expected, 'start')
    require(len(truth) == len(epochs), 'L5 truth coverage')
    pos, vel, clock = [], [], []
    for e, r in zip(epochs, truth):
        require(e['sample'] == int(r['sample']) and e['ranges'] == int(r['qualified']), 'L5 range qualification')
        fix = e['fix']
        require((fix or {}).get('count', 0) == int(r['used']), 'L5 satellite count')
        if fix:
            pos.append(math.dist(xyz(fix['ecef']), xyz(r)))
            vel.append(math.dist(xyz(fix['velocity']['ecef']), xyz(r, 'v')))
            clock.append(abs((e['gps']['week']-int(r['week']))*604800 + e['gps']['tow']-float(r['sow']))*1e9)
    require(max(pos) < 0.6 and max(vel) < 0.2 and max(clock) < 1, 'L5 truth bounds')
    return dict(**report, max_position_m=max(pos), max_velocity_mps=max(vel), max_clock_ns=max(clock))


def b1i(name, case, epochs, frames, fixes):
    base = (DATA / case.path).parent / 'results'
    ref = list(table(base / 'epochs.csv'))
    previous = list(table(base / 'frames.csv'))
    require(len(ref) == len(epochs) and len(previous) == len(frames), 'B1I coverage')
    position, edge, clocks = [], [], []
    for e, r in zip(epochs, ref):
        require((e['sample'], e['ranges'], (e['fix'] or {}).get('count', 0)) ==
                (int(r['sample']), int(r['available']), int(r['used'])), 'B1I availability')
        if e['fix']:
            require(e['system']['week'] == int(r['bdt_week']), 'B1I week')
            clocks.append(abs(e['system']['tow'] - float(r['bdt_sow']))*1e9)
            position.append(math.dist(xyz(e['fix']['ecef']), xyz(r, suffix='_m')))
    for f, r in zip(frames, previous):
        m = f['message']
        require((f['key']['prn'], m['id'], m['page'], m['corrected'], round(m['anchor']['tow']*1000)) ==
                (int(r['satellite'][1:]), int(r['id']), int(r['page'] or 0), int(r['corrected']), int(r['bdt_start_ms'])), 'B1I subframe')
        edge.append(abs(f['origin']-float(r['start_sample'])))
        require(abs(f['end']-int(r['decision_sample_exclusive'])) <= 1, 'B1I decision sample')
    require(max(edge) < 1 and max(position) < 1 and max(clocks) < 5, 'B1I baseline comparison')
    report = dict(max_baseline_m=max(position), max_start_samples=max(edge), max_clock_difference_ns=max(clocks))
    if name == 'rollover':
        require(Counter(e['system']['week'] for e in fixes) == {608: 58, 609: 8}, 'BDT cutover')
        require(sum(f['message']['corrected'] for f in frames) == 8, 'BCH corrections')
        rejected = {8: 'Unhealthy', 10: 'NoAccuracy', 13: 'TimeMismatch'}
        for e in fixes:
            for r in e['rows']:
                if r['prn'] in rejected:
                    require(r['range'] is None and r['status'] == rejected[r['prn']], 'B1I negative control')
        lon = math.radians(130)
        target = [6378137*math.cos(lon), 6378137*math.sin(lon), 0]
        report['max_position_m'] = max(math.dist(xyz(e['fix']['ecef']), target) for e in fixes)
        report['max_speed_mps'] = max(math.hypot(*xyz(e['fix']['velocity']['ecef'])) for e in fixes)
        require(report['max_position_m'] < 1.1 and report['max_speed_mps'] < 0.1, 'B1I truth bounds')
    return report


def l1c(name, case, epochs, frames):
    if name == 'l1c-sky':
        require(not frames and len(epochs) == 549 and all(e['receiver_tow'] is None and not e['fix'] for e in epochs), 'G28 false frame or time')
        rows = [e['rows'][0] for e in epochs]
        require(all(r['status'] == 'AwaitingFrame' and r['data']['state'] == r['pilot']['state'] == 'Locked' for r in rows), 'G28 lock')
        synced = sum(r['pilot']['reading']['secondary'] is not None for r in rows)
        require(synced == 543, 'G28 overlay phase')
        return dict(overlay_epochs=synced)

    # The same independent transmission, orbit, carrier, and FGI correlator
    # checks run against the Blood event stream and the original CSV outputs.
    def text(x):
        if x is None:
            return ''
        return str(x).lower()

    messages, times, observations = [], [], []
    for f in frames:
        m = f['message']
        info = m['cnav2']
        require(len(f['bits']) == 874, 'CNAV-2 bit count')
        messages.append(dict(satellite=f"G{f['key']['prn']:02}", start_sample=f['origin'], segment=str(f['segment']-1),
                             decision_sample_exclusive=f['end'], week=m['week'], start_sow=m['anchor']['tow'],
                             page=m['page'], toe_s=int(f['bits'][38:49], 2)*300, top_s=info['top'],
                             unhealthy=text(not m['healthy']), integrity=text(info['integrity']), tgd_s=text(info['tgd']),
                             isc_l1cp_s=text(info['pilot']), isc_l1cd_s=text(info['data']), continuous_time=text(info['continuous']),
                             **{k: info[k] for k in ('toi', 'itow', 'wn_op', 'ura_ed', 'ura_ned0')},
                             **{k+'_errors': info[k] for k in ('sf1', 'sf2', 'sf3')}))
    for e in epochs:
        fields = dict.fromkeys(('receiver_week', 'gps_week', 'gps_sow', 'x_m', 'y_m', 'z_m', 'clock_s',
                                'gdop', 'rms_m', 've_mps', 'vn_mps', 'vu_mps'), '')
        if e['fix']:
            f = e['fix']
            x, y, z = xyz(f['ecef'])
            vx, vy, vz = xyz(f['velocity']['ecef'])
            lat, lon = f['llh']['lat'], f['llh']['lon']
            v = vx*math.cos(lon)+vy*math.sin(lon)
            fields.update(x_m=x, y_m=y, z_m=z, gps_week=e['gps']['week'], gps_sow=e['gps']['tow'],
                          ve_mps=-vx*math.sin(lon)+vy*math.cos(lon), vn_mps=-v*math.sin(lat)+vz*math.cos(lat),
                          vu_mps=v*math.cos(lat)+vz*math.sin(lat), clock_s=f['bias'], gdop=f['dop']['gdop'], rms_m=f['rms'])
        times.append(dict(sample=e['sample'], elapsed_s=e['sample']/case.rate, available=str(e['ranges']),
                          used=str((e['fix'] or {}).get('count', 0)), receiver_sow=text(e['receiver_tow']), **fields))
        for r in e['rows']:
            obs = dict(sample=e['sample'], satellite=f"G{r['prn']:02}", status=r['status'], used=text(r['used']),
                       unhealthy='' if r['health'] is None else text(not r['health']), overlay='',
                       component={'Cd': 'GPS-L1CD', 'Cp': 'GPS-L1CP', None: ''}[r['source']],
                       pseudorange_m=text(r['range']), tx_week='', tx_sow='', x_m='', y_m='', z_m='', clock_s='', doppler_hz='')
            if r['range'] is not None:
                x, y, z = xyz(r['satellite']['position'])
                obs.update(x_m=x, y_m=y, z_m=z, clock_s=r['satellite']['clock'], tx_week=r['transmit']['week'],
                           tx_sow=r['transmit']['tow'], doppler_hz=r['doppler'])
                require(abs((e['receiver_tow']-obs['tx_sow']-obs['clock_s'])*LIGHT-r['range']) < .05, 'L1C range closure')
            for part in ('data', 'pilot'):
                component = r[part]
                v = component['reading'] if component['state'] == 'Locked' else None
                obs[part+'_state'] = component['state']
                obs[part+'_segment'] = str(max(0, component['segment']-1))
                obs[part+'_origin'] = text(v['edge'] if v else None)
                obs[part+'_hz'] = text((v['mean_hz'] if v['mean_hz'] is not None else v['hz']) if v else None)
                obs[part+'_cn0'] = text(v['cn0'] if v else None)
                if part == 'pilot' and v:
                    obs['overlay'] = text(v['secondary'])
            observations.append(obs)
    if name == 'skydel':
        import l1c_skydel as fgi
        _, reference = fgi.load(DATA/'l1c')
        result = fgi.verify(reference, messages, times, observations)
    else:
        import l1c_simulation as sim
        verify_motion = runpy.run_path(str(ROOT/'scripts/check-l1c.py'))['verify']
        result = verify_motion(sim.constellation(DATA/'reference/s4'), messages, times, observations)
    return {k: v for k, v in result.items() if k not in ('case', 'epochs', 'frames', 'fixes', 'first_fix_s', 'satellites', 'ranges')}


def verify(name, case, epochs):
    frames = [f for e in epochs for f in e['frames']]
    fixes = [e for e in epochs if e['fix']]
    ranges = sum(e['ranges'] for e in epochs)
    first = fixes[0]['sample']/case.rate if fixes else None
    result = dict(epochs=len(epochs), frames=len(frames), fixes=len(fixes), ranges=ranges, first_fix_s=first,
                  symbols=sum(e['symbols'] for e in epochs), events=dict(Counter(m['kind'] for e in epochs for m in e['events'])))
    if name == 'cttc':
        require(len(epochs) == 1000 and len(fixes) == 750 and first == 25.1, 'CTTC fix coverage')
        require(len(frames) == sum(r['frames'] for r in epochs[-1]['rows']) > 0, 'archived LNAV frames')
        for f in frames:
            lnav(f, case.rate)
        require(all(e['gps']['week'] == 1734 for e in fixes), 'wrong LNAV week')
        result.update(parity_words=10*len(frames))
    elif case.family == 'L1CA':
        result.update(l1ca(name, case, epochs, frames, fixes))
    elif name.endswith('-packed'):
        result.update(packed(case, epochs, frames, fixes))
    elif name == 's4':
        require((len(epochs), len(fixes), ranges, first) == (549, 334, 2672, 43.2), 'S4 coverage')
        result.update(s4(epochs, frames))
    elif name.startswith('texcup'):
        result.update(texcup_tracking(case, epochs))
        result.update(texcup(case, fixes))
    elif case.family == 'B1I':
        result.update(b1i(name, case, epochs, frames, fixes))
    elif case.family == 'L1C':
        result.update(l1c(name, case, epochs, frames))
    elif 'labsat4/File_L5' in case.path:
        policy = {'strict': 'Strict', 'research': 'Research', 'l1_reference': 'L1Reference'}[name[3:]]
        strict = policy == 'Strict'
        require(len(epochs) == 300 and len(frames) == 54, 'sky frame count')
        require((len(fixes), ranges, first) == ((0, 0, None) if strict else (167, 1002, 26.8)), 'L5 policy gating')
        require(all(e['policy'] == policy and e['research_only'] != strict for e in epochs), 'policy label')
        require(all(e['fix']['count'] == 5 for e in fixes), 'sky satellite count')
        mt = [f['message'] for f in frames if f['message']['id'] == 10]
        require(len(mt) == 12 and all(m['healthy'] is False and m['l1_healthy'] is True for m in mt), 'MT10 bits')
        expected = {(28, int(r['next_tow_s'])): r for r in table(DATA / 'reference/s1/I5_cnav.csv')}
        result.update(compare_bits([f for f in frames if f['key']['prn'] == 28], expected, 'sample'))
    else:
        result.update(l5_truth(case, epochs, frames))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cases', nargs='+', choices=[*CASES, 'all'])
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/gnsscope-blood')
    parser.add_argument('--plan', action='store_true')
    parser.add_argument('--determinism', action='store_true', help='repeat with separate worker modes and block sizes')
    args = parser.parse_args()
    failed = 0
    for name in (CASES if 'all' in args.cases else dict.fromkeys(args.cases)):
        case = CASES[name]
        try:
            preflight(name, case, args.binary)
            pair = None
            if case.path.endswith('.LS4'):
                pair = replace(case, path=str(Path(case.path).with_suffix('.dat')))
            if args.plan:
                print(name, 'ready')
                continue
            epochs, digest, seconds = run(args.binary, case, [], 4)
            report = verify(name, case, epochs)
            del epochs
            if pair:
                other, unpacked, _ = run(args.binary, pair, [], 4)
                del other
                require(unpacked == digest, 'native LS4 and unpacked IQ streams differ')
                report.update(packed_pair=True)
            if args.determinism:
                for mode, size in [('--serial', 37), ('--serial-search', 17), ('--serial-track', 59)]:
                    other, repeat, _ = run(args.binary, case, [mode, '--chunk-ms', str(size)], 1 if mode == '--serial' else 4)
                    del other
                    require(repeat == digest, f'{mode} / {size} ms mismatch')
            print(json.dumps(dict(case=name, sha256=digest, seconds=seconds, **report), allow_nan=False), flush=True)
        except (OSError, KeyError, IndexError, TypeError, ValueError, RuntimeError, AssertionError, ImportError) as error:
            failed += 1
            print(name, 'FAILED', error, file=sys.stderr, flush=True)
    return int(bool(failed))


if __name__ == '__main__':
    raise SystemExit(main())
