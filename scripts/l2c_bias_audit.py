"""Independent MT30 audit for the 109.66 s GNSScope L2 recording.

Run with ../Competition/b04-v25/.venv/bin/python -B scripts/l2c_bias_audit.py
from GNSScope. Use --run for an equivalent later export of this recording.
No receiver or reference-solver imports. Raw frames are checked against CM
decisions, then used to predict the exported code-to-GPS time difference and
to solve again from the geocenter. No surveyed position is assumed.
"""

import argparse
import csv
import hashlib
import json
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

import numpy as np


RC = Path(__file__).resolve().parents[1] / 'target/rc070'
PRNS = (3, 10, 25, 26, 28, 29, 31, 32)
SAMPLES = [*range(2_046_000, 1_121_845_248, 2_046_000), 1_121_845_248]
FS, L2, C = 10_230_000, 1_227_600_000, 299_792_458.0
MU, WE = 3.986005e14, 7.2921151467e-5
LSB = 2.0**-35
GAMMA = (77 / 60)**2


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def table(path, hashes):
    data = path.read_bytes()
    hashes[str(path)] = hashlib.sha256(data).hexdigest()
    reader = csv.DictReader(data.decode('utf8').splitlines())
    check(reader.fieldnames and len(set(reader.fieldnames)) == len(reader.fieldnames), str(path))
    rows = list(reader)
    check(all(None not in r and None not in r.values() for r in rows), f'ragged {path}')
    return rows


def crc(payload):
    # Polynomial long division. Input is 276 data bits, MSB first.
    word = int(payload, 2) << 24
    while word.bit_length() > 24:
        word ^= 0x1864CFB << (word.bit_length() - 25)
    return f'{word:024b}'


def encode(bits, state):
    # Fig 3-14 with newest bit in the low position. Independent of Viterbi.
    out = []
    for bit in bits:
        state = ((state << 1) | int(bit)) & 127
        out.extend((state & g).bit_count() & 1 for g in (0o117, 0o155))
    return out


def verify_symbols(bits, track, first, label):
    changes = [int(r['polarity_change']) for r in track]
    check(set(changes) <= {0, 1}, f'{label} invalid polarity')
    stream = np.bitwise_xor.accumulate(changes)[first:first + 2*len(bits)]
    # Resolve the six preceding encoder bits and global polarity using only
    # the first 12 symbols. Verify the rest continuously across all 8 frames.
    candidates = [(state, inv) for state in range(64) for inv in (0, 1)
                  if encode(bits[:6], state) == (stream[:12] ^ inv).tolist()]
    check(len(candidates) == 1, f'{label} ambiguous encoder start')
    state, inv = candidates[0]
    check(encode(bits, state) == (stream ^ inv).tolist(), f'{label} CM mismatch')


def uint(bits, start, width):
    return int(bits[start-1:start-1+width], 2)


def signed(bits, start, width, exponent=0):
    raw = uint(bits, start, width)
    return (raw - (int(bits[start-1]) << width)) * 2**exponent


def decode(prn, rows, track):
    label = f'G{prn:02}'
    check(len(rows) == 8 and len(track) == 5482, f'{label} incomplete series')
    times = np.array([float(r['fractional_sample']) for r in track])
    check(np.all(abs(np.diff(times) - FS/50) < 2) and
          all(int(r['block']) == j for j, r in enumerate(track)), f'{label} CM timing')
    frames = []
    for i, r in enumerate(rows):
        b = r['bits']
        check(re.fullmatch('[01]{300}', b) and crc(b[:276]) == b[276:], f'{label} CRC {i}')
        mt, tow = uint(b, 15, 6), 6*uint(b, 21, 17)
        block = int(r['block'])
        check(uint(b, 1, 8) == 0x8B and uint(b, 9, 6) == int(r['prn']) == prn and
              int(b[37]) == int(r['alert']) == int(r['crc_remainder']) == 0 and
              mt == int(r['type']) and mt in [(10,), (11,), (30,), (32, 33)][i % 4] and
              tow == int(r['next_tow_s']) == 116124 + 12*i and block == 353 + 600*i and
              int(r['sample']) == int(track[block]['sample']) == round(times[block]),
              f'{label} frame metadata {i}')
        frames.append(dict(bits=b, mt=mt, tow=tow, block=block, start=times[block],
                           ready=times[block + 600]))
    verify_symbols(''.join(f['bits'] for f in frames), track, frames[0]['block'], label)
    # This capture has no CEI cutover. Verify both broadcasts and all four
    # clock pages before allowing the first MT30 to span the next MT10/11.
    a, b, d = [f['bits'] for f in frames[:3]]
    toe = uint(a, 71, 11) * 300
    top = uint(a, 55, 11) * 300
    check(uint(a, 39, 13) == 2435 and a[52] == '0' and uint(b, 39, 11)*300 == toe and
          top < frames[0]['tow'] - 12 and max(abs(f['tow']-12-toe) for f in frames) <= 5400 and
          all(frames[i]['bits'][38:276] == frames[i+4]['bits'][38:276] for i in range(3)) and
          all(frames[i]['bits'][38:127] == d[38:127] for i in (3, 6, 7)) and
          uint(d, 61, 11)*300 == toe and uint(d, 39, 11)*300 == top and
          uint(d, 257, 8) == 2435 % 256, f'{label} inconsistent CEI')
    for f in frames[2::4]:
        # Table 30-IV, one-based positions 128..140 and 154..166. Do not
        # substitute ISC_L1CA at 141..153 or apply a frequency ratio here.
        f.update(tgd=signed(f['bits'], 128, 13), isc=signed(f['bits'], 154, 13))
    return times, frames, toe


def check_observations(epochs, obs, bank):
    check([int(e['sample']) for e in epochs] == SAMPLES, 'epoch grid')
    by_key = {(int(r['sample']), int(r['prn'])): r for r in obs}
    check(len(by_key) == len(obs) == len(epochs)*8, 'missing or duplicate observation')
    fixes, measurements, timing = [], [], []
    for e in epochs:
        sample = int(e['sample'])
        group = []
        for p in PRNS:
            where = f'{sample} G{p:02}'
            r = by_key.get((sample, p))
            check(r is not None, f'{where} missing')
            times, frames, toe = bank[p]
            count = sum(f['ready'] <= sample for f in frames)
            check(int(r['frames']) == count and r['used'] == str(count >= 3).lower(),
                  f'{where} frame availability')
            if not count:
                check(not any(r[k] for k in ('code_sow','tx_sow','type','frame_start','next_tow_s')),
                      f'{where} premature time')
                continue
            f = frames[count-1]
            check(int(r['type']) == f['mt'] and int(r['next_tow_s']) == f['tow'] and
                  abs(float(r['frame_start']) - f['start']) < 1 and
                  int(r['week']) == int(r['code_week']) == 2435, f'{where} header time')
            # Last complete CM interval, identified by the independent track.
            j = int(np.searchsorted(times, sample-FS/50, side='right')) - 1
            symbol = float(r['symbol_sample'])
            check(abs(times[j] - symbol) < 1 and (j-f['block']) % 75 == int(r['cl_phase']),
                  f'{where} symbol alignment')
            code = (f['tow'] - 12 + (j-f['block'])/50 +
                    (sample-symbol)/FS * (1 + float(r['doppler_hz'])/L2))
            dt = float(r['code_sow']) - code
            check(abs(dt) < 4e-11, f'{where} code time')
            if count < 3:
                check(not r['tx_sow'] and not r['pseudorange_m'], f'{where} premature measurement')
                continue
            page = frames[6 if count >= 7 else 2]
            raw = (float(e['rx_sow']) - float(r['code_sow'])) * C
            check(float(r['toe_s']) == toe and abs(raw-float(r['pseudorange_m'])) < 0.001 and
                  float(r['sigma_m']) > 0, f'{where} raw range')
            group.append(r)
            timing.append(dict(sample=sample, prn=p, mt30_next_tow_s=page['tow'],
                               code_error_ps=dt*1e12, symbol_error_samples=symbol-times[j],
                               tgd_raw=page['tgd'], isc_raw=page['isc']))
        check(int(e['frames']) == sum(int(by_key[sample,p]['frames']) for p in PRNS) and
              (e['status'] == 'fix') == bool(group), f'{sample} epoch status')
        if group:
            check(len(group) == int(e['n']) == 8 and sorted(map(int,e['prns'].split())) == list(PRNS)
                  and int(e['rx_week']) == int(e['gps_week']) == 2435 and
                  abs(float(e['rx_sow'])-float(e['clock_bias_s'])-float(e['gps_sow'])) < 4e-11,
                  f'{sample} receiver time or PRN set')
            fixes.append(e)
            measurements.extend(group)
    check(len(fixes) == 334, 'expected 334 fixes')
    return fixes, measurements, timing


def propagate(bank, tx):
    """Table 30-II. Inputs are [epoch, PRN], parameters broadcast across epochs."""
    def field(page, pos, width, power=0, unsigned=False):
        read = uint if unsigned else signed
        return np.array([read(bank[p][1][page]['bits'], pos, width) for p in PRNS])*2.**power

    toe = np.array([bank[p][2] for p in PRNS])
    t = tx - toe
    a0 = 26559710 + field(0,82,26,-9)
    a = a0 + field(0,108,25,-21)*t
    ecc = field(0,206,33,-34,True)
    mean = np.pi*field(0,173,33,-32) + t*(np.sqrt(MU/a0**3) + np.pi*(
        field(0,133,17,-44) + 0.5*t*field(0,150,23,-57)))
    anomaly = mean
    for _ in range(10):
        anomaly = mean + ecc*np.sin(anomaly)
    se, ce = np.sin(anomaly), np.cos(anomaly)
    clock = field(2,72,26,-35) + t*(field(2,98,20,-48) + t*field(2,118,10,-60))
    clock -= 2*np.sqrt(MU*a)*ecc*se/C**2
    phi = np.arctan2(np.sqrt(1-ecc**2)*se, ce-ecc) + np.pi*field(0,239,33,-32)
    s, c = np.sin(2*phi), np.cos(2*phi)
    u = phi + field(1,228,21,-30)*s + field(1,249,21,-30)*c
    radius = a*(1-ecc*ce) + field(1,180,24,-8)*s + field(1,204,24,-8)*c
    inc = (np.pi*(field(1,83,33,-32) + t*field(1,133,15,-44)) +
           field(1,148,16,-30)*s + field(1,164,16,-30)*c)
    node = np.pi*(field(1,50,33,-32) + t*(field(1,116,17,-44)-2.6e-9)) - WE*tx
    x, y = radius*np.cos(u), radius*np.sin(u)
    xyz = np.stack((x*np.cos(node)-y*np.cos(inc)*np.sin(node),
                    x*np.sin(node)+y*np.cos(inc)*np.cos(node), y*np.sin(inc)), axis=-1)
    return clock, xyz


def geometry(sat, corrected, state):
    theta = WE/C*(corrected-state[:,3:4])
    xy = (sat[:,:,0]+1j*sat[:,:,1])*np.exp(-1j*theta)
    diff = state[:,None,:3] - np.stack((xy.real, xy.imag, sat[:,:,2]), axis=-1)
    dist = np.linalg.norm(diff, axis=-1)
    return dist + state[:,3:4], diff/dist[:,:,None]


def solve(bank, code, raw, delay, sigma, group):
    tx = code.copy()
    for _ in range(3):
        base, sat = propagate(bank, tx)
        tx = code - (base + group)
    corrected = raw + C*(base + group)
    state = np.zeros((len(code),4))
    for _ in range(15):
        predicted, los = geometry(sat, corrected, state)
        residual = corrected - delay - predicted
        design = np.concatenate((los, np.ones_like(los[:,:,:1])), axis=-1)
        q, r = np.linalg.qr(design/sigma[:,:,None])
        check(np.all(np.linalg.cond(r) < 1e4), 'ill-conditioned geometry')
        rhs = np.einsum('ijk,ij->ik', q, residual/sigma)
        step = np.linalg.solve(r, rhs[:,:,None])[:,:,0]
        state += step
        if np.max(abs(step)) < 1e-7:
            return state, residual, base, sat
    raise ValueError('WLS convergence')


def column(rows, name):
    values = np.array([float(r[name]) for r in rows])
    check(np.isfinite(values).all(), f'nonfinite {name}')
    return values


def peak(x):
    return float(np.max(np.abs(x)))


def stats(x):
    return dict(mean=float(np.mean(x)), rms=float(np.sqrt(np.mean(x*x))),
                median=float(np.median(x)), p95=float(np.percentile(x,95)),
                max=float(np.max(x)))


def clock_test(code, tx, base, expected):
    # At this TOW a binary64 ULP is 14.55 ps. Subtracting the rounded
    # transmit time can cost half an ULP, below one MT30 LSB (29.10 ps).
    error = (code-tx-base-expected)*1e12
    check(peak(error) < 8, f'code minus tx clock mismatch {peak(error)} ps')
    return error


def residual_test(raw, delay, residual, reported, sat, base, code, tx, expected):
    # Invert the exported postfit range equation. Derive Earth rotation from
    # the measured time difference, without inserting either MT30 field.
    predicted, _ = geometry(sat, raw+C*(code-tx), reported)
    inferred = residual + predicted + delay - raw - C*base
    error = inferred-C*expected
    check(peak(error) < 1e-5, f'range correction mismatch {peak(error)} m')
    return error


def experiment(bank, fixes, obs, timing):
    def grid(key):
        return column(obs, key).reshape(-1,8)

    code, tx, raw = map(grid, ('code_sow','tx_sow','pseudorange_m'))
    sigma = grid('sigma_m')
    delay = grid('iono_m') + grid('tropo_m')
    tgd = column(timing,'tgd_raw').reshape(-1,8)*LSB
    isc = column(timing,'isc_raw').reshape(-1,8)*LSB
    group = -tgd + isc
    reported = np.column_stack([column(fixes,k) for k in ('x_m','y_m','z_m','clock_bias_s')])
    reported[:,3] *= C
    base, sat = propagate(bank, tx)
    clock_error = clock_test(code, tx, base, group)
    range_error = residual_test(raw, delay, grid('residual_m'), reported, sat, base, code, tx, group)
    for i, row in enumerate(timing):
        row.update(code_sow=code.flat[i], tx_sow=tx.flat[i], polynomial_plus_rel_s=base.flat[i],
                   expected_group_s=group.flat[i], clock_error_ps=clock_error.flat[i],
                   inferred_range_group_m=C*group.flat[i]+range_error.flat[i],
                   range_error_m=range_error.flat[i])

    nominal, residual, _, _ = solve(bank, code, raw, delay, sigma, group)
    position_error = np.linalg.norm(nominal[:,:3]-reported[:,:3], axis=1)
    bias_error = nominal[:,3]-reported[:,3]
    check(peak(position_error) < 1e-5 and peak(bias_error) < 1e-5, 'exported WLS mismatch')
    check(peak(np.sqrt(np.mean(residual**2, axis=1))-column(fixes,'rms_m')) < 1e-5,
          'epoch RMS mismatch')
    closure = dict(max_code_error_ps=peak(column(timing,'code_error_ps')),
                   max_clock_error_ps=peak(clock_error), max_range_error_m=peak(range_error),
                   max_position_m=peak(position_error), max_rx_clock_m=peak(bias_error))
    # §20.3.3.3.3.2 L2 P(Y) has -gamma*TGD with no ISC. Include the
    # separate mistake of scaling TGD but retaining the L2C ISC as well.
    cases = dict(no_isc=-tgd, no_tgd=isc, l2_py=-GAMMA*tgd,
                 gamma_with_isc=-GAMMA*tgd+isc, reversed_isc=-tgd-isc,
                 neither=np.zeros_like(group))
    summaries, differences = {}, []
    for name, correction in cases.items():
        state, _, _, _ = solve(bank, code, raw, delay, sigma, correction)
        diff = state-nominal
        distance = np.linalg.norm(diff[:,:3],axis=1)
        summaries[name] = dict(shift_3d_m=stats(distance), mean_clock_change_m=float(diff[:,3].mean()))
        for i, e in enumerate(fixes):
            differences.append(dict(sample=e['sample'], case=name, dx_m=diff[i,0], dy_m=diff[i,1],
                                    dz_m=diff[i,2], shift_3d_m=distance[i], dclock_m=diff[i,3]))
    return closure, summaries, differences


def negative_checks(inputs, epochs, obs, bank, fixes, used, timing):
    passed = {}

    def reject(name, expected, fn, *args):
        try:
            fn(*args)
        except ValueError as err:
            check(expected in str(err), f'{name} unexpected rejection {err}')
            passed[name] = str(err)
        else:
            raise ValueError(f'{name} escaped validation')

    rows, track = inputs[28]
    for i in (2,6):
        reject(f'missing_mt30_{i}', 'incomplete', decode, 28, rows[:i]+rows[i+1:], track)
        broken = rows.copy()
        bits = rows[i]['bits']
        broken[i] = dict(rows[i], bits=bits[:153]+str(1-int(bits[153]))+bits[154:])
        reject(f'bad_crc_{i}', 'CRC', decode, 28, broken, track)
        reject(f'bad_time_{i}', 'metadata', decode, 28,
               rows[:i]+[dict(rows[i],next_tow_s='0')]+rows[i+1:], track)
    # A forged, internally consistent pair must still fail against the CM tape.
    forged = rows.copy()
    for i in (2,6):
        b = rows[i]['bits']
        data = b[:165]+str(1-int(b[165]))+b[166:276]
        forged[i] = dict(rows[i], bits=data+crc(data))
    reject('both_mt30_resealed', 'CM mismatch', decode, 28, forged, track)
    reject('missing_obs', 'missing or duplicate', check_observations, epochs, obs[:-1], bank)
    reject('missing_epoch', 'epoch grid', check_observations, epochs[:-1], obs, bank)
    for name, factor_tgd, factor_isc in [('isc_sign',-1,-1), ('tgd_sign',1,1), ('units',-1e-9,1e-9)]:
        # Replace only the exporter-side transmit time, leaving frames intact.
        changed = used.copy()
        i = -1
        page = timing[i]
        delta = ((factor_tgd+1)*page['tgd_raw'] + (factor_isc-1)*page['isc_raw'])*LSB
        changed[i] = dict(used[i], tx_sow=float(used[i]['tx_sow'])-delta)
        reject(name, 'clock mismatch', experiment, bank, fixes, changed, timing)
    bad = [dict(used[0], residual_m=float(used[0]['residual_m'])+0.01), *used[1:]]
    reject('range_tamper', 'range correction mismatch', experiment, bank, fixes, bad, timing)
    return passed


def page_report(bank, timing):
    result = []
    for p in PRNS:
        _, frames, toe = bank[p]
        for f in frames[2::4]:
            group = (f['isc']-f['tgd'])*LSB
            rows = [r for r in timing if r['prn'] == p and r['mt30_next_tow_s'] == f['tow']]
            check(len(rows) == (240 if f['tow']==116148 else 94), f'G{p:02} MT30 coverage')
            result.append(dict(prn=p,week=2435,toe_s=toe,start_sow=f['tow']-12,next_tow_s=f['tow'],
                               start_sample=f['start'],ready_sample=f['ready'],used_epochs=len(rows),
                               first_code_sow=rows[0]['code_sow'],last_code_sow=rows[-1]['code_sow'],
                               tgd_raw=f['tgd'],isc_l2c_raw=f['isc'],tgd_s=f['tgd']*LSB,
                               isc_l2c_s=f['isc']*LSB,group_ns=group*1e9,range_group_m=group*C,
                               max_clock_error_ps=peak(column(rows,'clock_error_ps')),
                               max_range_error_m=peak(column(rows,'range_error_m'))))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, default=RC/'round4/reference')
    parser.add_argument('--run', type=Path, default=RC/'round4/final')
    parser.add_argument('--name', default=datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
    args = parser.parse_args()
    check(re.fullmatch('[A-Za-z0-9][A-Za-z0-9_-]*',args.name), 'invalid output directory name')
    out = RC/'round5/bias'/args.name
    check(not out.exists() and out.resolve() == out, 'output must be new and local')
    hashes = {}
    inputs = {p: (table(args.reference/f'G{p:02}_frames.csv', hashes),
                  table(args.reference/f'G{p:02}_track.csv', hashes)) for p in PRNS}
    bank = {p: decode(p,*inputs[p]) for p in PRNS}
    epochs = table(args.run/'epochs-4.csv', hashes)
    obs = table(args.run/'obs-4.csv', hashes)
    fixes, used, timing = check_observations(epochs, obs, bank)
    closure, cases, differences = experiment(bank, fixes, used, timing)
    pages = page_report(bank, timing)
    rejected = negative_checks(inputs, epochs, obs, bank, fixes, used, timing)
    report = dict(python=sys.version, numpy=np.__version__, sha256=hashes,
                  script_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  frames=sum(len(v[1]) for v in bank.values()), mt30=len(pages),
                  fixes=len(fixes), observations=len(used), negative_checks=rejected,
                  model='IS-GPS-200N 30.3.3.3.1.1.1, signed 13-bit x 2^-35 s. '
                        'Add -TGD+ISC_L2C to SV clock, subtract clock from code time, '
                        'add c*clock to raw pseudorange. L2 P(Y) uses -(77/60)^2*TGD.',
                  scope='Paired QR WLS with exported raw code, atmosphere, satellite set and sigma fixed. '
                        'Recompute transmit times, orbits, Earth rotation and receiver clock for each case. '
                        'Differences from nominal L2C quantify sensitivity only. No absolute accuracy '
                        'or improvement can be inferred without independent position truth.',
                  closure=closure, counterfactuals=cases)
    out.mkdir(parents=True, exist_ok=False)
    for name, records in [('mt30',pages), ('observations',timing), ('shifts',differences)]:
        with (out/f'{name}.csv').open('x', newline='', encoding='utf8') as stream:
            writer = csv.DictWriter(stream,fieldnames=records[0].keys())
            writer.writeheader()
            writer.writerows(records)
    with (out/'audit.json').open('x', encoding='utf8') as stream:
        json.dump(report,stream,indent=2,allow_nan=False)
    print(out)
    print(f"{len(pages)} MT30 pages, {len(fixes)} fixes, {len(used)} measurements, {len(rejected)} negatives")
    print(closure)
    for name, row in cases.items():
        print(name, row['shift_3d_m'])
    print(report['scope'])


if __name__ == '__main__':
    main()
