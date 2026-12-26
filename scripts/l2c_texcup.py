"""Prepare the 2019-05-09 TEX-CUP rover excerpt for independent L2C validation."""
import argparse
import csv
import hashlib
import json
import math
import struct
from collections import defaultdict
from datetime import datetime
from itertools import combinations
from pathlib import Path

import numpy as np

START = datetime(2019, 5, 9, 18, 2, 0)  # UTC in both exported logs
WEEK, SOW = divmod(int((START - datetime(1980, 1, 6)).total_seconds()) + 18, 604800)
SURVEY = range(30, 240)
STATIC = range(300, 476)
DRIVE = range(476, 633)
FS = 10_230_000


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unpack(words, lane):
    """Offset within a four-byte RadioLynx group, in disk order."""
    require(lane in (0, 1) and len(words) % 4 == 0, 'unexpected RadioLynx lane or length')
    b = np.arange(256)[:, None]
    mask = 1 << np.arange(3, -1, -1)
    table = np.where((b >> 4) & mask, 1, -1) * np.where(b & mask, 3, 1)
    return table.astype(np.float32)[words[lane::4]].ravel()


def baseband(data, lane, chunk=1_000_000):
    """Mix 151/600 cycles per input sample, then resample 10 MHz to 10.23 MHz."""
    from scipy.signal import firwin, resample_poly
    require(chunk > 0 and chunk % 1000 == 0 and len(data) % 1000 == 0, 'unaligned input')
    filt = firwin(36 * 1023 + 1, 0.45 / 1023, window=('kaiser', 7.)).astype(np.float32)
    lo = np.exp(-2j * np.pi * 151 * np.arange(600) / 600).astype(np.complex64)
    # 1000 samples of overlap exceed the FIR radius and preserve polyphase alignment.
    oscillator = np.tile(lo, (chunk + 2000) // 600 + 2)
    for start in range(0, len(data), chunk):
        end = min(start + chunk, len(data))
        a, b = max(start - 1000, 0), min(end + 1000, len(data))
        signal = unpack(data[a:b], lane) * oscillator[a % 600:a % 600 + b - a]
        iq = resample_poly(signal, 1023, 1000, window=filt)
        part = iq[(start-a)//1000*1023:(end-a)//1000*1023]
        yield np.clip(np.rint(part.view(np.float32)*16), -127, 127).astype('i1')


def convert(source, out, lane):
    size = source.stat().st_size
    require(size in (50_007_840_768, 3_000_000_000), 'expected May 9 rover file or 340–640 s excerpt')
    data = np.memmap(source, mode='r', dtype=np.uint8, offset=0 if size == 3_000_000_000 else 3_400_000_000,
                     shape=(3_000_000_000,))
    digest = hashlib.sha256(data).hexdigest()
    require(digest == '49118510765e0de77d8a22bd0464e7157cf7f59caf11b952ac9e38014b1cf0b1',
            'May 9 rover excerpt SHA-256 mismatch')
    print('RadioLynx SHA-256', digest, flush=True)
    result = hashlib.sha256()
    with out.open('xb') as f:
        for block in baseband(data, lane):
            f.write(block)
            result.update(block)
    require(out.stat().st_size == 6_138_000_000, 'unexpected IQ length')
    print('L2C IQ SHA-256', result.hexdigest(), flush=True)


def checked(path, expected):
    with path.open('rb') as f:
        require(hashlib.file_digest(f, 'sha256').hexdigest() == expected, f'changed input {path}')
    return path


def log(path):
    rows = {}
    with path.open(encoding='latin1') as f:
        for line in f:
            if line.startswith('#') or not line.strip():
                continue
            fields = line.rstrip().split('\t')
            utc = datetime.strptime(' '.join(fields[:2]), '%Y/%m/%d %H:%M:%S.%f')
            t = (utc - START).total_seconds()
            require(t.is_integer() and t not in rows, f'bad epoch in {path}')
            rows[int(t)] = fields
    return rows


def ecef(lat_deg, lon_deg, height, north, east, up):
    lat, lon = math.radians(lat_deg), math.radians(lon_deg)
    c, s = math.cos(lat), math.sin(lat)
    cl, sl = math.cos(lon), math.sin(lon)
    e2 = 6.6943799901413165e-3
    n = 6378137 / math.sqrt(1-e2*s*s)
    xyz = [(n+height)*c*cl, (n+height)*c*sl, (n*(1-e2)+height)*s]
    horizontal = up*c - north*s
    v = [horizontal*cl - east*sl, horizontal*sl + east*cl, north*c + up*s]
    return np.array(xyz), np.array(v)


def sbf_velocities(path):
    # Septentrio PVTGeodetic block 4007. North, east and up are in m/s.
    data = path.read_bytes()
    i, result = 0, {}
    while (i := data.find(b'$@', i)) >= 0:
        require(i+8 <= len(data), 'incomplete SBF header')
        block, size = struct.unpack_from('<HH', data, i+4)
        # The checksum-pinned release ends eight bytes short of a GPSRawCA
        # block (4017). It is unrelated to the complete PVTGeodetic records.
        if (block & 8191, size, len(data)-i) == (4017, 60, 52):
            break
        require(size >= 8 and size % 4 == 0 and i+size <= len(data), 'bad SBF block')
        if block & 8191 == 4007:
            require(size >= 56, 'incomplete PVTGeodetic block')
            tow, week, mode, error, vn, ve, vu = struct.unpack_from('<IHBB28xfff', data, i+8)
            if not error and (mode & 15) in (4, 6) and week == WEEK and tow % 1000 == 0:
                t = tow//1000 - SOW
                require(t not in result and math.hypot(vn, ve, vu) < 100, 'bad antenna velocity')
                result[t] = np.array([vn, ve, vu])
        i += size
    return result


def reference(folder, out):
    rtk = log(checked(folder/'asterx4_rtk.log', '39fc3cfaf14f4c05182c831a08a6bd4e77a394209b6481c9faca6408d928f9eb'))
    ins = log(checked(folder/'ground_truth.log', '4189205159faf4d8e2e7ff476d8596acac581d31f0c4b7b9dde91884d079acbb'))
    sbf = sbf_velocities(checked(folder/'asterx4.sbf', 'ca858bc94d59ef832e98ca046cd41e469916bbafb0df4c3e9567e91ad10d771d'))
    positions, velocities, alignment = {}, {}, []
    for t in (*SURVEY, *STATIC, *DRIVE):
        r, g = rtk[t], ins[t]
        require(r[2] == '4' and max(map(float, r[6:9])) < .05, f'RTK quality at {t}')
        # Both position and velocity come from the AsteRx4 antenna. The IMU
        # export is only a cross-check of time, axes and reference point.
        positions[t], velocities[t] = ecef(float(r[3]), float(r[4]), float(r[5])+float(r[10]),
                                          *(sbf[t] if t in DRIVE else (0, 0, 0)))
        origin, _ = ecef(*map(float, g[4:7]), 0, 0, 0)
        alignment.append(math.dist(positions[t], origin))
    offset = {dt: float(np.median([math.dist(sbf[t], list(map(float, ins[t+dt][18:21])))
                                   for t in DRIVE])) for dt in (-18, -1, 0, 1, 18)}
    require(offset[0] < .1 and min(offset, key=offset.get) == 0, 'velocity time or axis mismatch')
    fixed = np.mean([positions[t] for t in SURVEY], axis=0)
    spread = max(math.dist(positions[t], fixed) for t in STATIC)
    require(spread < .05 and max(math.hypot(*map(float, ins[t][18:21])) for t in STATIC) < .05,
            'stationary interval is moving')
    out.mkdir(parents=True)
    with (out/'truth.csv').open('x', newline='') as f:
        writer = csv.writer(f)
        writer.writerow('gps_week gps_sow x_m y_m z_m vx_mps vy_mps vz_mps'.split())
        for t in (*STATIC, *DRIVE):
            writer.writerow([WEEK, SOW+t, *(fixed if t in STATIC else positions[t]), *velocities[t]])
    report = dict(gps_week=WEEK, start_sow=SOW, survey_epochs=len(SURVEY), static_ecef_m=fixed.tolist(),
                  static_max_displacement_m=spread, max_log_separation_m=max(alignment),
                  drive_peak_speed_mps=max(math.hypot(*velocities[t]) for t in DRIVE),
                  median_velocity_difference_by_shift_mps=offset)
    (out/'reference.json').write_text(json.dumps(report, indent=2, allow_nan=False)+'\n')
    print(json.dumps(report))


def rinex_phases(path):
    """Read the L2P phase from the pinned 1 Hz RINEX 2.11 export (17 fields)."""
    checked(path, '53575f03d742acf0753ea56869b68cdabb440740cc7e9d076f74cf8866dd20a6')
    phases = {}
    with path.open() as f:
        for line in f:
            if 'END OF HEADER' in line:
                break
        for line in f:
            hour, minute, second = map(float, line[9:26].split())
            t = hour*3600 + minute*60 + second - SOW % 86400
            if t > DRIVE.stop:
                break
            require(t.is_integer() and int(line[28]) == 0, 'unexpected RINEX epoch')
            n = int(line[29:32])
            ids = line[32:].strip() + ''.join(next(f)[32:].strip() for _ in range((n-1)//12))
            require(len(ids) == n*3, 'missing RINEX satellites')
            for j in range(0, n*3, 3):
                phase = next(f)[32:48]
                for _ in range(3):
                    next(f)
                if ids[j] == 'G' and phase[:14].strip() and not int(phase[14].strip() or 0) & 1:
                    phases[int(t), int(ids[j+1:j+3])] = float(phase[:14])
    return phases


def interpolate(x, y, t, limit):
    j = np.searchsorted(x, t)
    if j < len(x) and x[j] == t:
        return y[j]
    if j == 0 or j == len(x) or x[j] - x[j-1] > limit:
        return None
    return np.interp(t, x[j-1:j+1], y[j-1:j+1])


def phase_changes(folder, ref):
    # The only PVT fields read for antenna identification are GPS time and
    # sample index. Never compare positions before choosing the antenna.
    with (folder/'epochs.csv').open() as f:
        times = [(float(r['gps_sow'])-SOW, int(r['sample'])/FS) for r in csv.DictReader(f)
                 if r['status'] == 'fix' and int(r['gps_week']) == WEEK]
    require(len(times) >= 2 and (np.diff(times, axis=0) > 0).all(), 'invalid fix times')
    gps, rx = np.array(times).T
    schedule = {t: interpolate(gps, rx, t, .201) for t in (*STATIC, *DRIVE)}
    arcs = defaultdict(list)
    with (folder/'carrier.csv').open() as f:
        for r in csv.DictReader(f):
            key = (int(r['prn']), r['segment'], r['origin_sample'])
            arcs[key].append((float(r['center_sample'])/FS, float(r['cycles'])))
    changes = {}
    for (sv, _, _), arc in arcs.items():
        samples, cycles = np.array(arc).T
        require((np.diff(samples) > 0).all(), 'out-of-order CL carrier')
        residuals = {}
        for t, time in schedule.items():
            if time is None or (t, sv) not in ref or not samples[0] <= time <= samples[-1]:
                continue
            phase = interpolate(samples, cycles, time, .021)
            if phase is None:
                continue
            # RINEX phase grows with range. Integrated CL Doppler has the opposite sign.
            residuals[t] = phase + ref[t, sv]
            if t-1 in residuals:
                changes[t, sv] = residuals[t] - residuals[t-1]
    return changes


def differences(changes, interval):
    common = changes[0].keys() & changes[1].keys()
    pairs = [(a, b) for t in interval[1:] for a, b in combinations(sorted(k for k in common if k[0] == t), 2)]
    require(pairs, 'no common one-second phase differences')
    # Difference across satellites to remove the two independent receiver clocks.
    return [dict(pairs=len(pairs), rms_cycles=float(np.sqrt(np.mean([(v[a]-v[b])**2 for a, b in pairs]))))
            for v in changes]


def identify(rinex, lane0, lane1):
    ref = rinex_phases(rinex)
    changes = [phase_changes(folder, ref) for folder in (lane0, lane1)]
    report = {'static': differences(changes, STATIC), 'drive': differences(changes, DRIVE)}
    print(json.dumps(report, indent=2, allow_nan=False))
    a, b = report['drive']
    require(b['pairs'] >= 100 and b['rms_cycles'] < .1 and 3*b['rms_cycles'] < a['rms_cycles'],
            'lane 1 does not reproduce the same-antenna phase check')


def intervals(comparison):
    """Report the two measured phases and the one-second change of reference separately."""
    from l2c_accuracy import metrics
    groups = {'static': [], 'transition': [], 'drive': []}
    with comparison.open() as f:
        rows = list(csv.DictReader(f))
    require([int(r['sample']) for r in rows] == list(range(FS//5, 300*FS+1, FS//5)),
            'expected all 1500 epochs of the May 9 excerpt')
    for r in rows:
        if r['epoch_status'] != 'fix':
            continue
        require(int(r['gps_week']) == WEEK and r['error_3d_m'] and r['velocity_error_3d_mps'],
                f'unmatched position or velocity at epoch {r["epoch"]}')
        t = float(r['gps_sow']) - SOW
        require(STATIC.start <= t <= DRIVE[-1], 'outside the measured interval')
        key = 'static' if t <= STATIC[-1] else 'drive' if t >= DRIVE.start else 'transition'
        groups[key].append(r)
    answer = {}
    for key, group in groups.items():
        require(group, f'no matched {key} fixes')
        answer[key] = {k: metrics([float(r[k]) for r in group]) for k in
                       ('error_horizontal_m', 'error_3d_m', 'velocity_error_3d_mps')}
    print(json.dumps(answer, indent=2, allow_nan=False))


def cm_publications(symbols, epochs):
    """Reconstruct the default 200 ms publication schedule from completed CM windows."""
    period, step = FS // 50, FS // 5
    channels = defaultdict(list)
    for row in symbols:
        prn, segment, start = int(row['prn']), int(row['segment']), float(row['sample'])
        track = channels[prn]
        require(row['locked'] == 'true' and 0 <= start < epochs * step, 'invalid CM symbol')
        ordinal = 1
        if track:
            _, prev, origin, count = track[-1]
            require(start > origin and segment in (prev, prev + 1), 'unordered CM track')
            if segment == prev:
                require(abs(start - origin - period) < 1, 'gap in continuous CM track')
                ordinal = count + 1
            else:
                require(count >= 3, 'unconfirmed CM track')
        # The Rust tracker rounds a nonnegative origin to the nearest sample, ties up.
        track.append((math.floor(start + .5) + period, segment, start, ordinal))

    expected, pending = {}, {}
    for prn, track in channels.items():
        require(track[-1][3] >= 3 and track[-1][0] <= epochs * step, 'incomplete CM track')
        i = 0
        for sample in range(step, epochs * step + 1, step):
            while i < len(track) and track[i][0] <= sample:
                i += 1
            if not i:
                continue
            _, segment, start, count = track[i - 1]
            if count < 3:
                first = i - count
                pending[sample, prn] = track[first + 2][0] - sample
            else:
                # Unlocked rows keep the last CM origin until another segment starts.
                expected[sample, prn] = segment, start
    return expected, pending


def check_publications(rows, expected):
    keys = iter(sorted(expected))
    for row in rows:
        key = int(row['sample']), int(row['prn'])
        require(next(keys, None) == key, f'unexpected publication order or satellite at {key}')
        segment, start = expected[key]
        require(int(row['segment']) == segment and abs(float(row['symbol_sample']) - start) < 1e-6,
                f'wrong CM segment or origin at {key}')
    require(next(keys, None) is None, 'truncated publication list')


def admission(symbols, observations):
    """Check the May 9 lane 1 recording with default L2C settings, independent of PVT."""
    with symbols.open() as f:
        expected, pending = cm_publications(csv.DictReader(f), 1500)
    require({n for _, n in expected} == {1, 4, 7, 8, 9, 17, 30} and len(expected) == 10481
            and len(pending) == 19, 'unexpected coverage for the May 9 excerpt')
    with observations.open() as f:
        check_publications(csv.DictReader(f), expected)
    withheld = [{'epoch': s // (FS // 5), 'prn': n, 'remaining_samples': pending[s, n]}
                for s, n in sorted(pending)]
    print(json.dumps(dict(rows=len(expected), awaiting_confirmation=withheld), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(required=True)
    prepare = sub.add_parser('convert')
    prepare.add_argument('source', type=Path)
    prepare.add_argument('out', type=Path)
    prepare.add_argument('--lane', type=int, choices=(0, 1), required=True)
    prepare.set_defaults(func=convert)
    truth = sub.add_parser('reference')
    truth.add_argument('folder', type=Path)
    truth.add_argument('out', type=Path)
    truth.set_defaults(func=reference)
    antenna = sub.add_parser('identify')
    for name in ('rinex', 'lane0', 'lane1'):
        antenna.add_argument(name, type=Path)
    antenna.set_defaults(func=identify)
    summary = sub.add_parser('intervals')
    summary.add_argument('comparison', type=Path, help='truth.csv written by l2c_accuracy.py --truth-only')
    summary.set_defaults(func=intervals)
    publication = sub.add_parser('admission')
    publication.add_argument('symbols', type=Path, help='symbols.csv written by l2c_tracking')
    publication.add_argument('observations', type=Path, help='l2c_pvt observations or Rune satellite CSV')
    publication.set_defaults(func=admission)
    args = parser.parse_args()
    func = vars(args).pop('func')
    func(**vars(args))
