"""B1I single-pass IQ, navigation and PVT checks. All inputs stay offline."""
import argparse
from collections import Counter
import csv
import hashlib
import math
from pathlib import Path
from statistics import median
import subprocess

import numpy as np

import qa_common as qa
from qa_common import require

# BKG BRDC 2017/240 CN, RTKLIB 71db0ffa eph2pos at BDT 608:115920.
# Select Toe 115200, AODE 1 and AODC 0, then subtract TGD1 from the clock.
SJTU = {
    'C01': (-32241313.032206278, 27150076.06439737, -875522.8149491375, 0.0004112625863801753),
    'C02': (4402588.399279052, 41900158.40976396, 1297263.0561896802, 9.360232246410907e-05),
    'C03': (-14734789.007915592, 39523344.49491914, -45976.4386477099, -0.0002616766342946514),
    'C04': (-39599325.949557714, 14433895.05914281, -289501.5777996939, 8.72605260438204e-05),
    'C06': (-12565629.557663508, 37755976.25578719, 14615070.5486982, 6.803350873297542e-06),
    'C08': (-25293564.692981966, 27195134.722645994, 19779931.940629736, -0.000591297176464345),
    'C09': (-3545363.503744576, 42166982.75260234, -628164.373710726, -0.0008746616600520271),
    'C13': (-9979029.037279623, 28260379.451808006, 29538287.680191386, 0.0007164005868624793),
}
FGI = {'C07': 2345, 'C09': 762, 'C10': 3229, 'C11': -1628, 'C13': 5126, 'C14': 3363}
C = 299792458.
RF = 1561098000.


def convert(raw, iq, case):
    """Mix the real quarter-rate IF, keeping all 80 filter history samples."""
    from scipy.signal import firwin, upfirdn
    packed = case == 'sjtu'
    n, expected = {
        'sjtu': (749899776, 'c7d9f786dc2f6f388cd9b8cc994943a2ed6920d1954143ce24daef1262581194'),
        'fgi': (qa.FGI_B1I_PREFIX, '63512d0e8c6a52086a7cb65452deb6f1c9e3360e4ed69377e1b30079d7a19010'),
        'fgi-full': (qa.FGI_B1I_BYTES, '777b162cc26ea94581784cef9de949ecd121448d49371ffaf3076f269266b117'),
    }[case]
    if case != 'fgi':
        require(raw.stat().st_size == n, f'{case} size')
    if packed:
        require(qa.digest(raw.with_suffix('.sdrx')) ==
                '066db3b25db3c9ff4673dfc53592bf6853dd90e08ea2357f008846d815848c04', 'SJTU XML')
    sha = hashlib.sha256()
    taps = firwin(81, .222, window=('kaiser', 6.))
    tail = np.zeros(80, dtype=complex)
    with raw.open('rb') as src, iq.open('xb') as dst:
        while n:
            part = src.read(min(n, 1 << 20))
            require(part and len(part) % 4 == 0, 'Incomplete IF input')
            n -= len(part)
            sha.update(part)
            x = np.frombuffer(part, dtype=np.int8)
            if packed:
                x = (np.column_stack((x & 15, (x >> 4) & 15)).ravel()+8) % 16 - 7.5
            z = (x.reshape(-1, 4) * [1, -1j, -1, 1j]).ravel()
            y = upfirdn(taps, np.concatenate((tail, z)), down=4)[20:20+z.size//4]
            tail = z[-80:].copy()
            np.clip(np.rint(y.view(np.float64)*20), -128, 127).astype(np.int8).tofile(dst)
    require(sha.hexdigest() == expected, 'IF digest')
    return sha.hexdigest()


def xyz(row):
    return [float(row[k]) for k in ('x_m', 'y_m', 'z_m')]


def replay(binary, iq, out, prns, fs, offset):
    for mode, order, chunk in [('parallel', prns, 131072), ('serial', prns[::-1], 65537)]:
        cmd = [binary, iq, out/mode, fs, offset, ','.join(map(str, order)), mode, chunk, 6000]
        subprocess.run(list(map(str, cmd)), check=True)

    def read(name):
        path = out/'parallel'/name
        require(path.read_bytes() == (out/'serial'/name).read_bytes(), f'Chunk-dependent {name}')
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        require(all(None not in r and None not in r.values() for r in rows), name)
        return rows

    frames, epochs, obs = map(read, ('frames.csv', 'epochs.csv', 'observations.csv'))
    n = iq.stat().st_size // 2
    require([int(e['sample']) for e in epochs] == [*range(fs//5, n, fs//5), n], 'Missing epoch or tail')
    sats = [f'C{i:02}' for i in sorted(prns)]
    require(len(obs) == len(epochs)*len(sats), 'Observation count')
    for i, e in enumerate(epochs):
        rows = obs[i*len(sats):(i+1)*len(sats)]
        require([r['satellite'] for r in rows] == sats and all(r['sample'] == e['sample'] for r in rows), i)
        require(sum(r['used'] == 'true' for r in rows) == int(e['used']) and
                sum(bool(r['pseudorange_m']) for r in rows) == int(e['available']), i)
        require(bool(e['bdt_sow']) == bool(e['x_m']) == (int(e['used']) >= 4), i)
        for r in rows:
            require(r['component'] == ('BDS-B1I-D2' if r['satellite'] <= 'C05' else 'BDS-B1I-D1'), r)
            require(bool(r['pseudorange_m']) == (r['status'] == 'Available'), r)
            if not r['pseudorange_m']:
                require(r['used'] == 'false' and not r['tx_sow'] and not r['x_m'], r)
                continue
            require(r['sat_h1'] == 'false' and int(r['ura_index']) < 15 and r['state'] == 'Locked', r)
            require(any(f['satellite'] == r['satellite'] and f['segment'] == r['segment'] and f['orbit']
                        and int(f['decision_sample_exclusive']) <= int(e['sample']) for f in frames), r)
            dt = (int(e['receiver_week']) - int(r['tx_week'])) * 604800
            dt += float(e['receiver_sow']) - float(r['tx_sow']) - float(r['clock_s'])
            require(abs(dt*C - float(r['pseudorange_m'])) < .05, 'Code and clock closure')
    return frames, epochs, obs


def reference_ecef(latitude, longitude, h):
    phi, lam = math.radians(latitude), math.radians(longitude)
    e2 = .00669437999014132
    n = 6378137 / math.sqrt(1 - e2*math.sin(phi)**2)
    return [(n+h)*math.cos(phi)*math.cos(lam), (n+h)*math.cos(phi)*math.sin(lam), (n*(1-e2)+h)*math.sin(phi)]


def code_doppler(rows, fs):
    return max(abs(float(v['pseudorange_m']) - float(u['pseudorange_m']) +
                   (int(v['sample'])-int(u['sample']))/fs*float(v['doppler_hz'])*C/RF)
               for u, v in zip(rows, rows[1:]))


def shanghai(frames, epochs, obs):
    xml = reference_ecef(31.025035, 121.439447, 36.31)
    fixes = [r for r in epochs if r['x_m']]
    require(Counter(r['used'] for r in epochs) == {'0': 201, '4': 47, '6': 1, '8': 51}, 'Fix coverage')
    require(all(r['bdt_week'] == '608' and abs(float(r['bdt_sow'])-float(r['elapsed_s'])-115897.947897) < .00001
                for r in fixes), 'BDT drift')
    distance = [math.dist(xml, xyz(r)) for r in fixes]
    speed = [math.hypot(*(float(r[k]) for k in ('ve_mps', 'vn_mps', 'vu_mps'))) for r in fixes]
    require(max(distance) < 7 and max(speed) < .6, 'SJTU coordinate or velocity regression')
    stats = {}
    for sat, ref in SJTU.items():
        geo = sat <= 'C04'
        nav = [f for f in frames if f['satellite'] == sat]
        step = 600 if geo else 6000
        require(len(nav) == (98 if geo else 9) and all(int(r['bdt_start_ms']) ==
                (115898400 if geo else 115902000) + j*step for j, r in enumerate(nav)), sat)
        b, = [f for f in nav if f['orbit']]
        require(b['orbit'] == ('Geo' if geo else 'Igso') and b['bdt_week'] == '608' and
                b['toe_s'] == '115200' and b['sent_sow'] == '115920' and b['aodc'] == '0' and b['aode'] == '1', sat)
        de, dc = math.dist(ref[:3], xyz(b)), abs(ref[3]-float(b['clock_s']))
        require(de < .001 and dc < 1e-14, (sat, de, dc))
        rows = [r for r in obs if r['satellite'] == sat and r['used'] == 'true']
        require(len(rows) == (52 if sat in ('C01', 'C03') else 51 if geo else 99), sat)
        diff = code_doppler(rows, 6250000)
        require(diff < 1.5, (sat, 'Doppler sign or scale'))
        stats[sat] = dict(orbit=b['orbit'], frames=len(nav), used=len(rows), ecef_difference_m=de,
                          clock_difference_s=dc, max_code_doppler_difference_m=diff)
    require(all(not r['pseudorange_m'] for r in obs if r['satellite'] not in SJTU), 'C05/C07 false range')
    require(len({f['segment'] for f in frames if f['satellite'] == 'C05'}) > 1 and
            all(r['state'] == 'Miss' for r in obs if r['satellite'] == 'C07'), 'Negative controls')
    return dict(satellites=stats, fixes=len(fixes), first_s=float(fixes[0]['elapsed_s']), max_speed_mps=max(speed),
                median_xml_distance_m=median(distance), max_xml_distance_m=max(distance))


def finland(frames, epochs, obs):
    require(not frames and not any(e['receiver_sow'] for e in epochs), 'False frame on short input')
    result = {}
    for sat, expected in FGI.items():
        hz = [float(r['doppler_hz']) for r in obs if r['satellite'] == sat and r['state'] == 'Locked']
        require(len(hz) >= 5 and abs(median(hz)-expected) < 5, sat)
        result[sat] = dict(locked_epochs=len(hz), median_doppler_hz=median(hz))
    return dict(satellites=result, seconds=2, frames=0, fixes=0)


def finland_full(iq, frames, epochs, obs):
    import b1i_fgi as fgi
    require(len(epochs) == 307 and int(epochs[-1]['sample']) == qa.FGI_B1I_BYTES//4, 'FGI tail')
    require(len(frames) == 53 and all(f['corrected'] == '0' for f in frames), 'FGI D1 coverage')
    fixes = [e for e in epochs if e['x_m']]
    require(fixes == epochs[123:] and Counter(e['used'] for e in fixes) == {'4': 90, '5': 94}, 'FGI fixes')
    require(all(e['available'] == e['used'] and float(e['elapsed_s']) == int(e['sample'])/fgi.FS
                for e in epochs), 'FGI coverage or time')
    require(all(e['bdt_week'] == '421' and abs(float(e['bdt_sow'])-float(e['elapsed_s'])-466133.681486) < .00005
                for e in fixes), 'FGI BDT')
    reference = reference_ecef(60.161086788889, 24.545448080556, 54.1640000026673)
    distance = [math.dist(reference, xyz(e)) for e in fixes]
    speed = [math.hypot(*(float(e[k]) for k in ('ve_mps', 'vn_mps', 'vu_mps'))) for e in fixes]
    require(median(distance) < 9 and max(distance) < 16 and max(speed) < 1., 'FGI position or velocity')
    stats = {}
    for sat in FGI:
        nav = [f for f in frames if f['satellite'] == sat]
        rows = [r for r in obs if r['satellite'] == sat]
        stats[sat] = fgi.navigation(sat, nav)
        used = [r for r in rows if r['used'] == 'true']
        require(all(bool(r['pseudorange_m']) == (r['used'] == 'true') for r in rows), sat)
        segments = Counter(r['segment'] for r in rows)
        stats[sat].update(used=len(used), status=Counter(r['status'] for r in rows), segments=segments)
        expected = {'C07': {'0': 218, '1': 89}, 'C13': {'0': 74, '1': 188, '2': 45}}
        require(segments == expected.get(sat, {'0': 307}), (sat, 'tracking segments', segments))
        if sat == 'C13':
            require(not used and stats[sat]['status']['Unhealthy'] == 60 and
                    all((r['sat_h1'] == 'true') == (r['status'] == 'Unhealthy') for r in rows), sat)
            require([i for i, r in enumerate(rows, 1) if r['sat_h1']] == [*range(64, 75), *range(214, 263)],
                    'C13 health carried across a loss')
            continue
        if sat == 'C07':
            require([int(r['sample']) for r in used] == [int(e['sample']) for e in fixes
                    if float(e['elapsed_s']) <= 43.6 and float(e['elapsed_s']) != 31.2], sat)
            require(all(not r['orbit'] and not r['sat_h1'] and not r['pseudorange_m'] for r in rows
                        if r['segment'] != '0'), 'C07 used a stale ephemeris after loss')
            require([(rows[i-1]['state'], rows[i-1]['status']) for i in (156, 219, 236)] ==
                    [('Weak', 'NoLock'), ('Miss', 'NoLock'), ('Locked', 'AwaitingTime')], 'C07 reacquisition')
        else:
            require(len(used) == len(fixes), sat)
        diff = code_doppler(used, fgi.FS)
        require(diff < 1.5, (sat, 'Doppler sign or scale', diff))
        stats[sat]['max_code_doppler_difference_m'] = diff
    reference_frames = fgi.c11_reference(iq, [f for f in frames if f['satellite'] == 'C11'])
    return dict(satellites=stats, c11_open_loop=reference_frames, frames=len(frames), epochs=len(epochs),
                seconds=float(epochs[-1]['elapsed_s']), fixes=len(fixes), first_s=float(fixes[0]['elapsed_s']),
                used_ranges=sum(int(e['used']) for e in fixes), max_speed_mps=max(speed),
                median_reference_distance_m=median(distance), max_reference_distance_m=max(distance))


def rollover(args, out, iq):
    import b1i_simulation as sim
    data = sim.simulate(args.input, iq)
    frames, epochs, obs = replay(args.binary, iq, out, sim.PRNS, sim.FS, sim.IF)
    fixes = [r for r in epochs if r['x_m']]
    require(Counter(r['bdt_week'] for r in fixes) == {'608': 58, '609': 8}, 'BDT rollover')
    require(all(r['used'] == '5' for r in fixes), 'Unexpected satellite count')
    error = [math.dist(sim.RX, xyz(r)) for r in fixes]
    speed = [math.hypot(*(float(r[k]) for k in ('ve_mps', 'vn_mps', 'vu_mps'))) for r in fixes]
    clock = [abs((int(r['bdt_week'])-608)*604800 + float(r['bdt_sow']) - sim.START - float(r['elapsed_s']))
             for r in fixes]
    require(max(error) < 2 and max(speed) < .15 and max(clock) < 5e-9, 'Synthetic PVT regression')
    rejects = {8: 'Unhealthy', 10: 'NoAccuracy', 13: 'TimeMismatch'}
    stats = {}
    for prn, v in data.items():
        sat = f'C{prn:02}'
        nav = [f for f in frames if f['satellite'] == sat]
        require([int(f['corrected']) for f in nav] == [0, 1, 0, 0, 0] and
                [int(f['bdt_start_ms']) for f in nav] == list(range(604770000, 604800000, 6000)), sat)
        orbit = 'Meo' if prn in (11, 14) else 'Igso'
        require(nav[2]['orbit'] == orbit and nav[2]['toe_s'] == str(sim.TOE), sat)
        rows = [r for r in obs if r['satellite'] == sat]
        used = sum(r['used'] == 'true' for r in rows)
        if prn in rejects:
            require(not any(r['pseudorange_m'] for r in rows) and
                    all(r['status'] == rejects[prn] for r in rows[-66:]), sat)
            stats[sat] = dict(orbit=orbit, used=used, rejected=rejects[prn])
            continue
        require(used == 66, sat)
        pairs = [(r, e) for r, e in zip(rows, epochs) if r['pseudorange_m']]
        t = sim.START + np.array([float(e['elapsed_s']) for _, e in pairs])
        rx = np.array([(int(e['receiver_week'])-608)*604800 + float(e['receiver_sow']) for _, e in pairs])
        delay = sim.delay(v, t)
        predicted = -RF*(delay - sim.delay(v, t-.2))/.2
        dhz = max(abs(predicted - [float(r['doppler_hz']) for r, _ in pairs]))
        dr = max(abs(C*(delay + (rx - t)) - [float(r['pseudorange_m']) for r, _ in pairs]))
        require(dhz < .4 and dr < 1.5, (sat, dhz, dr))
        stats[sat] = dict(orbit=orbit, used=used, max_range_error_m=float(dr), max_doppler_error_hz=float(dhz))
    return dict(satellites=stats, fixes=len(fixes), max_speed_mps=max(speed), max_error_m=max(error),
                median_error_m=median(error), max_clock_error_s=max(clock))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary', type=Path, required=True)
    p.add_argument('--input', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--case', choices=('sjtu', 'fgi', 'fgi-full', 'rollover'), required=True)
    args = p.parse_args()
    out = qa.fresh_directory(args.out)
    iq = out/'b1i.iq'
    if args.case == 'rollover':
        source_hash = qa.digest(args.input)
        report = rollover(args, out, iq)
    else:
        packed = args.case == 'sjtu'
        source_hash = convert(args.input, iq, args.case)
        prns = [1, 2, 3, 4, 5, 6, 7, 8, 9, 13] if packed else [7, 9, 10, 11, 13, 14]
        results = replay(args.binary, iq, out, prns, 6250000 if packed else 6500000, 0)
        if args.case == 'fgi-full':
            report = finland_full(iq, *results)
        else:
            report = (shanghai if packed else finland)(*results)
    iq_hash = qa.digest(iq)
    if args.case == 'fgi-full':
        require(iq_hash == '0ef15c6e79c1155ba6745e9dbda8d881469accc5ab2f0fe8827fe1d1768d857d', 'FGI IQ digest')
    qa.save(out/'summary.json', dict(passed=True, case=args.case, input_slice_sha256=source_hash,
                                     iq_sha256=iq_hash, identical_csv=3, **report))


if __name__ == '__main__':
    main()
