"""Compare Skydel L1C IQ reception against the published FGI-GSRx correlators."""
from collections import Counter

import numpy as np
from scipy.io import loadmat

from l1c_simulation import crc
from qa_common import FGI_L1C, FGI_L1C_IQ, FGI_L1C_MAT, digest, require

FS = 25_000_000
PRNS = (4, 5, 9, 11, 12, 18, 20, 25, 26, 28, 29, 31)


def header(toi):
    # SF1 begins with the high TOI bit followed by the eight seed bits.
    bits = [int(c) for c in f'{toi & 255:08b}']
    for i in range(43):
        bits.append(sum(bits[i+j] for j in (0, 1, 2, 3, 4, 7)) % 2)
    return np.array([0] + bits) ^ (toi >> 8)


def frame(symbols, prn, toi):
    require(len(symbols) == 1852 and np.array_equal(symbols[:52], header(toi)) and
            np.array_equal(symbols[-52:], header(toi+1)), (prn, toi, 'FGI SF1'))
    coded = ''.join(map(str, symbols[52:1800].reshape(46, 38).T.ravel()))
    # The systematic bits from the reference receiver need no LDPC repair.
    a, b = coded[:600], coded[1200:1474]
    require(a == crc(a[:-24]) and b == crc(b[:-24]) and int(b[:8], 2) == prn, (prn, toi, 'CRC or SV'))

    def signed(start, width):
        return int(a[start:start+width], 2) - (int(a[start]) << width)

    itow = int(a[13:21], 2)
    return dict(toi=toi, itow=itow, week=int(a[:13], 2), start_sow=itow*7200 + (toi-1)*18,
                page=int(b[8:14], 2), toe_s=int(a[38:49], 2)*300, top_s=int(a[21:32], 2)*300,
                wn_op=int(a[566:574], 2), unhealthy=bool(int(a[32])), ura_ed=signed(33, 5),
                ura_ned0=signed(459, 5), integrity=bool(int(a[565])), tgd_s=signed(526, 13)*2**-35,
                isc_l1cp_s=signed(539, 13)*2**-35, isc_l1cd_s=signed(552, 13)*2**-35)


def reference(data):
    tracks = data['trackData']['gpsl1c']['channel']
    observations = data['obsData']['gpsl1c']['channel']
    require(len(tracks) == len(observations) == len(PRNS), 'FGI channel count')
    result = {}
    for track, obs, prn in zip(tracks, observations, PRNS):
        sat = f'G{prn:02}'
        eph = data['ephData']['gpsl1c'][prn-1]
        require(track['SvId'] == obs['SvId'] == {'satId': prn} and
                all(obs[k] == 1 for k in ('bPreambleOk', 'bParityOk', 'bEphOk')), sat)
        # MATLAB reports the 1-based millisecond at the end of the first
        # symbol of TOI 269. Its saved correlators also contain TOI 268.
        first = obs['firstSubFrame']//10 - 1
        samples = obs['sampleCount'][9::10] - obs['codePhase'][9::10] * FS/1_023_000
        freq = obs['carrFreq'][9::10]
        prompt = track['dataI_P'][9::10] * obs['preambleSign']
        require(len(samples) == len(prompt) == len(freq) == 11900 and
                np.all(np.abs(np.diff(samples) - FS/100) < 2), sat)
        require(eph['TOI'] == 269 and obs['tow'] == 429624, sat)
        frames = {}
        for delta in range(-1, 5):
            i, toi = first + 1800*delta, eph['TOI'] + delta
            fields = frame((prompt[i:i+1852] < 0).astype(int), prn, toi)
            for key, ref in [('week', 'weekNumber'), ('itow', 'ITOW'), ('toe_s', 't_oe'), ('top_s', 't_op'),
                             ('wn_op', 'WN_OP'), ('unhealthy', 'health'), ('ura_ed', 'URA_ED'), ('ura_ned0', 'URA_NED0'),
                             ('integrity', 'ISF'), ('tgd_s', 'T_GD'), ('isc_l1cp_s', 'ISC_L1CP'), ('isc_l1cd_s', 'ISC_L1CD')]:
                require(fields[key] == eph[ref], (sat, toi, key, fields[key], eph[ref]))
            require(fields['start_sow'] == obs['tow']+18*delta and fields['page'] == 3+delta and
                    fields['week'] == 2281 and fields['wn_op'] == fields['week'] % 256 and
                    fields['start_sow'] < fields['top_s'] == 432000 and not fields['unhealthy'], (sat, fields))
            frames[toi] = (fields, samples[i-1], samples[i+1851])
        result[sat] = dict(frames=frames, samples=samples, freq=freq, first=first)
    return result


def load(folder):
    # Check the complete input and reference against the published digests before parsing the MAT.
    for name, (size, expected) in FGI_L1C.items():
        path = folder/name
        require(path.stat().st_size == size and digest(path) == expected, f'Expected {name}, SHA-256 {expected}')
    data = loadmat(folder/FGI_L1C_MAT, simplify_cells=True, variable_names=['trackData', 'obsData', 'ephData'])
    return folder/FGI_L1C_IQ, reference(data)


def check_frame(row, ref):
    toi = int(row['toi'])
    require(toi in ref['frames'] and row['continuous_time'] == 'true' and row['segment'] == '0', row)
    fields, first, end = ref['frames'][toi]
    for key, expected in fields.items():
        actual = row[key]
        if isinstance(expected, bool):
            require(actual == str(expected).lower(), (row, key, expected))
        else:
            require(float(actual) == expected, (row, key, expected))
    errors = (abs(float(row['start_sample']) - first), abs(int(row['decision_sample_exclusive']) - end))
    require(all(error < 3 for error in errors), (row, errors))
    return errors


def check_track(row, ref, part):
    if part == 'pilot' and row['overlay']:
        require(0 <= int(row['overlay']) < 1800, row)
    locked = row[part+'_state'] == 'Locked'
    require(row[part+'_segment'] == '0' and all(bool(row[part+k]) == locked for k in ('_origin', '_hz', '_cn0')), row)
    if not locked:
        return None
    at = float(row[part+'_origin'])
    hz = float(row[part+'_hz'])
    age = (int(row['sample']) - at) / FS
    require(.00999 < age < .02001 and abs(hz) < 5000 and 0 < float(row[part+'_cn0']) < 65, row)
    # FGI processed 119 s. Do not extrapolate its last phase or Doppler
    # beyond that boundary. The full 120 s is covered by the state checks.
    if int(row['sample']) > FS*119:
        return None
    times = ref['samples']
    right = int(np.searchsorted(times, at))
    i = min((max(0, right-1), min(right, len(times)-1)), key=lambda k: abs(times[k]-at))
    delay, frequency = abs(at-times[i]), abs(hz-ref['freq'][i])
    require(delay < 1 and frequency < 20, (row, delay, frequency))
    if part == 'pilot' and row['overlay']:
        require(int(row['overlay']) == (i+1-ref['first']) % 1800, row)
    return delay, frequency


def check_rejection(row, decoded):
    status = 'TimeMismatch' if decoded else 'AwaitingFrame'
    if row['data_state'] != 'Locked':
        status = 'NoLock'
    require(row['status'] == status and row['unhealthy'] == ('false' if decoded else '') and
            row['used'] == 'false' and not any(row[k] for k in (
                'component', 'pseudorange_m', 'tx_week', 'tx_sow', 'x_m', 'y_m', 'z_m', 'clock_s', 'doppler_hz')), row)


def verify(refs, frames, epochs, obs):
    require(len(epochs) == 600 and len(obs) == 7200 and len(refs) == 12, 'Incomplete Skydel IQ')
    for i, e in enumerate(epochs, 1):
        require(int(e['sample']) == i*(FS//5) and float(e['elapsed_s']) == i/5 and
                e['used'] == e['available'] == '0' and not any(e[k] for k in (
                    'receiver_week', 'receiver_sow', 'gps_week', 'gps_sow', 'x_m', 'y_m', 'z_m', 'clock_s',
                    'gdop', 'rms_m', 've_mps', 'vn_mps', 'vu_mps')), e)
    require({r['satellite'] for r in frames} == set(refs), 'Missing or unrecognized sender')
    decisions = [(int(r['decision_sample_exclusive']), r['satellite']) for r in frames]
    require(decisions == sorted(decisions), 'Out-of-order CNAV-2 decisions')
    stats, errors = {}, {k: [] for k in ('data', 'pilot', 'frames')}
    for sat, ref in refs.items():
        received = [r for r in frames if r['satellite'] == sat]
        tois = [int(r['toi']) for r in received]
        missing = sorted(set(ref['frames']) - set(tois))
        require(tois == sorted(ref['frames']), (sat, 'unexpected frame sequence', tois, 'missing', missing))
        errors['frames'].extend(check_frame(f, ref) for f in received)
        rows = [r for r in obs if r['satellite'] == sat]
        require([r['sample'] for r in rows] == [e['sample'] for e in epochs], sat)
        for j, r in enumerate(rows):
            require(r['pilot_state'] == 'Locked' and bool(r['overlay']) == (j >= 6), r)
            if j >= 7:
                require((int(r['overlay']) - int(rows[j-1]['overlay'])) % 1800 in (19, 20, 21), r)
            for part in ('data', 'pilot'):
                pair = check_track(r, ref, part)
                if pair is not None:
                    errors[part].append(pair)
            check_rejection(r, int(received[0]['decision_sample_exclusive']) <= int(r['sample']))
        states = Counter(r['data_state'] for r in rows)
        first = next((int(r['sample']) for r in rows if r['data_state'] == 'Locked'), None)
        require(first is not None and first <= FS*2 and states['Locked'] >= 400 and all(
                r['data_state'] in ('Locked', 'Weak') for r in rows if int(r['sample']) >= first), (sat, states))
        stats[sat] = dict(first_data_lock_epoch_s=first/FS, data=states, pilot_locked=len(rows),
                          overlay_epochs=sum(bool(r['overlay']) for r in rows), toi=tois, missed=missing,
                          status=Counter(r['status'] for r in rows))
    metrics = {}
    for part in ('data', 'pilot'):
        delay, hz = np.asarray(errors[part]).T
        require(np.median(delay) < .1 and np.median(hz) < 1, part)
        metrics[part] = dict(compared=len(delay), median_samples=float(np.median(delay)), max_samples=float(max(delay)),
                             median_hz=float(np.median(hz)), max_hz=float(max(hz)))
    start, end = np.max(errors['frames'], axis=0)
    return dict(case='skydel', epochs=len(epochs), observations=len(obs), reference_frames=72,
                frames=len(frames), missed_frames=72-len(frames), reference_seconds=119, tail_epochs=5,
                max_start_samples=float(start), max_decision_samples=float(end), tracking=metrics,
                satellites=stats, status=Counter(r['status'] for r in obs), ranges=0, fixes=0)
