#!/usr/bin/env python3
"""Exercise GNSScope Blood directly from recorded IQ without writing to the fixture tree."""

import argparse
import bisect
from collections import Counter
import csv
from dataclasses import dataclass
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
import statistics
import subprocess
import sys
import time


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
                candidates = e['candidates']
                e['fix'] = candidates.get((candidates['selected'] or '').lower())
                require(sum(r['used'] for r in rows) == (e['fix'] or {}).get('count', 0), 'inconsistent geometry')
                if e['fix']:
                    require(all(math.isfinite(v) for v in xyz(e['fix']['ecef'])), 'nonfinite solution')
                # The original bytes, including all soft symbols and plots, are in the digest.
                e['symbols'] = len(e['symbols'])
                epochs.append(e)
        except BaseException:
            p.kill()
            raise
        require(p.wait() == 0, f'receiver exited with {p.returncode}')
    require(epochs and last == epochs[-1]['total'], 'incomplete stream')
    return epochs, digest.hexdigest(), round(time.monotonic() - started, 3)


def compare_bits(actual, expected, sample_field):
    found = {(f['key']['prn'], f['message']['anchor']['tow']): f for f in actual}
    require(len(found) == len(actual) and found.keys() == expected.keys(), 'missing, extra or duplicate frames')
    require(all(found[k]['bits'] == r['bits'] for k, r in expected.items()), 'navigation bit mismatch')
    maximum = max(abs(found[k]['origin'] - float(r[sample_field])) for k, r in expected.items())
    require(maximum < 2, f'frame origin error {maximum} samples')
    return dict(bits=len(found)*300, max_start_samples=maximum)


def s4(epochs, frames):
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
    pos, travel, ranges = [], [], []
    for r in table(base / 'positions.csv'):
        if (r['method'], r['atmosphere']) == ('fractional', '1'):
            current = at[int(r['file_s'])*10230000]
            pos.append(math.dist(xyz(current['fix']['ecef']), xyz(r, suffix='_m')))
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
    return dict(**report, ephemeris_fields=(len(fields)+1)*len(sv), compared_ranges=len(travel),
                max_position_difference_m=max(pos), max_tx_difference_m=max(travel), max_range_difference_m=max(ranges))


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
            require(len(f['bits']) == 300 and f['bits'][:8] in ('10001011', '01110100'), 'LNAV preamble')
            require(abs((f['end']-f['origin'])/case.rate-6) < 0.0001, 'LNAV measured edges')
        require(all(e['gps']['week'] == 1734 for e in fixes), 'wrong LNAV week')
    elif name == 's4':
        require((len(epochs), len(fixes), ranges, first) == (549, 334, 2672, 43.2), 'S4 coverage')
        result.update(s4(epochs, frames))
    elif name.startswith('texcup'):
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
            for path in (args.binary, DATA / case.path):
                require(path.is_file(), f'missing {path}')
            if args.plan:
                print(name, 'ready')
                continue
            epochs, digest, seconds = run(args.binary, case, [], 4)
            report = verify(name, case, epochs)
            del epochs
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
