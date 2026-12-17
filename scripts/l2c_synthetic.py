"""Offline eight-SV GPS L2C truth fixture. Run from the repository root with Python -B.

  scripts/l2c_synthetic.py generate --out target/rc070/round5/sim/drive [--seed INT] [--cn0-offset-db DB]
  scripts/l2c_synthetic.py verify --input target/rc070/round5/sim/drive \
      --out target/rc070/round5/sim/frozen [--binary PATH] [--strict]

Only verify launches a receiver. The generator consumes CNAV bits, never track or fix files.
"""
import argparse
import ast
import hashlib
import json
import math
from collections import deque
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import time

import numpy as np

import s1_reference
from s1_cnav import decode as viterbi
import s4_reference_pvt as ref

ROOT = Path(__file__).resolve().parents[1]
SIM = ROOT / 'target/rc070/round5/sim'
R4 = ROOT / 'target/rc070/round4'
FROZEN = R4 / 'clean-build/release/examples/l2c_pvt'
PRNS = (3, 10, 25, 26, 28, 29, 31, 32)
FS, RF, N = 10_230_000, 1_227_600_000, 204_600
WEEK, T0, DURATION = 2435, 116153.125, 54
SEED, SIGMA = 2435116153, 19.0
LAT, LON, HEIGHT = 39.76, 116.55, 68.
ENU = ref.enu(math.radians(LAT), math.radians(LON))
E2 = 6.6943799901413165e-3
RADIUS = 6378137 / math.sqrt(1 - E2 * ENU[2, 2]**2)
ORIGIN = (RADIUS + HEIGHT) * ENU[2] - [0, 0, RADIUS * E2 * ENU[2, 2]]


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def save(path, data):
    with path.open('x') as f:
        json.dump(data, f, indent=2, allow_nan=False)
        f.write('\n')


def trajectory(t):
    # Analytic turning vehicle in the initial tangent plane, seconds since sample 0.
    a = .032*t + .35
    offset = [375*(math.sin(a)-math.sin(.35)), 375*(math.cos(.35)-math.cos(a)), 0.]
    velocity = [12*math.cos(a), 12*math.sin(a), 0.]
    return ORIGIN + offset @ ENU, velocity @ ENU


def pocket():
    # Only execute the generators from the S1 SHA-256 checked source, without SDR bindings.
    env = dict(np=np, L2CM={}, L2CL={})
    for node in ast.parse(s1_reference.read_reference()).body:
        if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
            name = node.targets[0].id
            if name in ('CHIP', 'L2CM_R_init_1', 'L2CL_R_init_1'):
                env[name] = ast.literal_eval(node.value)
        if isinstance(node, ast.FunctionDef) and node.name in (
                'gen_code_L2CM', 'gen_code_L2CL', 'gen_code_L2C', 'mod_code'):
            exec(compile(ast.Module([node], []), 'pocket.py', 'exec'), env)
    return env


def navigation(prn, checksums):
    path = R4 / f'reference/G{prn:02}_frames.csv'
    require(digest(path) == checksums[str(path.relative_to(ROOT))], f'Changed frames: {path}')
    frames = ref.load_frames(path)  # checks CRC-24Q and header against each row
    start = frames[0]['next_tow_s'] - 12
    require(start % 12 == 0 and start + 12*len(frames) > T0 + DURATION and start + 1 < T0,
            'Insufficient contiguous frames or convolutional warmup')
    for i, row in enumerate(frames):
        require(row['prn'] == prn and not row['alert'] and row['next_tow_s'] == start + 12*(i+1),
                f'Invalid navigation sequence G{prn:02}')
    issues = [ref.decode(group) for _, group in ref.issues(frames)]
    require(issues and issues[0]['week'] == WEEK and all(e == issues[0] for e in issues), 'CEI change')
    # K=7, rate 1/2, MSB newest. Never reset between adjacent 300-bit messages.
    bits = ''.join(r['bits'] for r in frames)
    reg, symbols = 0, []
    for bit in bits:
        reg = (reg >> 1) | (int(bit) << 6)
        symbols.extend((reg & g).bit_count() % 2 for g in (0o171, 0o133))
    symbols = np.array(symbols, dtype=np.int8)
    require(viterbi(symbols) == (bits, 0), 'CNAV round trip failed')
    return start, issues[0], 1 - 2*symbols


def propagation(e, t):
    rx, _ = trajectory(t)
    tow = T0 + t
    tau = .075
    for _ in range(4):
        tx = tow - tau
        sat, relativity = ref.orbit(e, tx)
        a = ref.WE * tau
        x, y, z = sat
        line = np.array([x*math.cos(a)+y*math.sin(a), y*math.cos(a)-x*math.sin(a), z]) - rx
        rho = np.linalg.norm(line)
        _, elevation, ion, trop = ref.delays(rx, line/rho, tow, e['iono'])
        tau = (rho + trop + ion)/ref.C
    dt = ref.wrap(tx-e['toc_s'])
    clock = e['af0_s'] + dt*(e['af1'] + dt*e['af2']) + relativity
    group = clock - e['tgd_s'] + e['isc_l2c_s']
    # Signed delay in samples and carrier cycles. Subtract no large absolute RF time tags.
    code = FS * (tau - group)
    carrier = RF * (clock - (rho + trop - ion)/ref.C)
    return code, carrier, elevation, rho, clock, ion, trop


def channel(prn, generators, checksums, diagnostics, cn0_offset_db):
    start, eph, signs = navigation(prn, checksums)
    cm = generators['gen_code_L2CM'](prn)
    cl = generators['gen_code_L2CL'](prn)
    require(len(cm) == 20460 and len(cl) == 75*len(cm) and not cm[1::2].any() and not cl[::2].any(),
            'Invalid CM/CL slots')
    # Precompute the two symbol polarities for each CL phase (1.5 s, aligned to GPS week).
    chips = np.stack([cl.reshape(75, -1) + sign*cm for sign in (1, -1)])
    require(np.all(np.abs(chips) == 1), 'Bad chip sign')
    knots = np.array([propagation(eph, i/50) for i in range(DURATION*50+1)])
    require(knots[:, 2].min() > 0, 'Satellite below horizon')
    cn0 = 50 + 4*math.sin(math.radians(knots[0, 2])) + cn0_offset_db
    amplitude = SIGMA * math.sqrt(2 * 10**(cn0/10) / FS)
    for i in range(0, len(knots), 10):
        code, phase, el, rho, clock, ion, trop = knots[i]
        diagnostics.append(dict(prn=prn, sample=i*N, elevation_deg=el, range_m=rho, clock_s=clock,
                                tgd_s=eph['tgd_s'], isc_s=eph['isc_l2c_s'], ion_m=ion, trop_m=trop,
                                code_delay_samples=code, carrier_cycles=phase, total_cn0_dbhz=cn0))
    return int((T0-start)*FS), signs, chips, knots, amplitude


def spreading(offset, signs, chips, d0, d1):
    # Invert the affine code clock over one read block. Integrate rectangular TDM
    # slots over [n,n+1), including the fractional contribution at every transition.
    origin = offset - d0
    scale = 1 - (d1-d0)/N
    first = math.floor(origin/10)
    last = math.floor((origin+scale*N)/10)
    symbol, k = divmod(first, 20460)
    require(0 <= symbol and last//20460 < len(signs), 'Signal outside available CNAV')
    def sequence(j):
        return chips[int(signs[j] < 0), j % 75]
    values = np.concatenate([sequence(j) for j in range(symbol, last//20460+1)])[k:k+last-first+1]
    edges = (10*np.arange(1, len(values)) + (10*first-origin)) / scale
    indices = edges.astype(np.int32)
    lengths = np.diff(indices, prepend=0, append=N)
    wave = np.repeat(values.astype(np.float32), lengths)
    valid = len(indices) - int(indices[-1] == N)
    wave[indices[:valid]] -= (edges[:valid] - indices[:valid]) * np.diff(values)[:valid]
    return wave


def render(i, bank, fraction, seed):
    # Each absolute 20 ms block has its own noise stream, independent of scheduling.
    rng = np.random.Generator(np.random.PCG64([seed, i]))
    iq = rng.standard_normal((N, 2), dtype=np.float32) * np.float32(SIGMA)
    for offset, signs, chips, knots, amplitude in bank:
        (d0, p0), (d1, p1) = knots[i:i+2, :2]
        wave = spreading(offset+i*N, signs, chips, d0, d1)
        wave *= np.float32(amplitude)
        angle = fraction*np.float32(math.tau*(p1-p0)) + np.float32(math.tau*(p0 % 1))
        iq[:, 0] += wave*np.cos(angle)
        iq[:, 1] += wave*np.sin(angle)
    np.rint(iq, out=iq)
    clipped = np.count_nonzero((iq < -128) | (iq > 127))
    return np.clip(iq, -128, 127).astype('i1'), clipped


def generate(out, workers, seed=SEED, cn0_offset_db=0.):
    begin = time.monotonic()
    require(1 <= workers <= 32, 'Expected 1..32 workers')
    require(seed >= 0 and math.isfinite(cn0_offset_db), 'Expected nonnegative seed and finite C/N0 offset')
    manifest = (R4/'reference/manifest.sha256').read_text().splitlines()
    hashes = {name: sha for sha, name in (line.split(maxsplit=1) for line in manifest)}
    generators = pocket()
    diagnostics = []
    bank = [channel(p, generators, hashes, diagnostics, cn0_offset_db) for p in PRNS]
    ref.write_csv(out/'propagation.csv', diagnostics)
    truth = []
    for i in range(DURATION*50+1):
        xyz, velocity = trajectory(i/50)
        truth.append(dict(sample=i*N, gps_week=WEEK, gps_sow=T0+i/50,
                          **dict(zip('x_m y_m z_m vx_mps vy_mps vz_mps'.split(), [*xyz, *velocity]))))
    ref.write_csv(out/'truth.csv', truth)
    fraction = (np.arange(N, dtype=np.float32) + .5) / np.float32(N)
    path = out/'L2C.dat'
    clipped = 0
    with path.open('xb') as f, ThreadPoolExecutor(workers) as pool:
        pending = deque()
        for i in range(DURATION*50 + workers):
            if i < DURATION*50:
                pending.append(pool.submit(render, i, bank, fraction, seed))
            if i >= workers:
                block, count = pending.popleft().result()
                f.write(block)
                clipped += count
                if (i-workers+1) % 500 == 0:
                    print((i-workers+1)//50, 's written', flush=True)
    require(path.stat().st_size == FS*DURATION*2, 'Incomplete IQ')
    info = dict(week=WEEK, start_sow=T0, duration_s=DURATION, prns=PRNS, sample_rate_hz=FS,
                rf_hz=RF, encoding='Int8 I,Q zero IF', seed=seed, cn0_offset_db=cn0_offset_db,
                noise_sigma_per_axis=SIGMA,
                numpy=np.__version__, workers=workers, clipped_components=int(clipped),
                pocket_sha256=s1_reference.SHA256, pocket_commit=s1_reference.COMMIT,
                frames={k:v for k,v in hashes.items() if k.endswith('_frames.csv')},
                origin_wgs84=[LAT,LON,HEIGHT], trajectory='Local ENU, speed 12 m/s, heading from east toward north = 0.35 + 0.032*t rad',
                timing='Ideal receiver clock, GPST at sample n = start + n/fs. SV polynomial + relativity, code adds ISC_L2C - TGD. Earth rotated during flight.',
                atmosphere='MT30 Klobuchar scaled by (77/60)^2. Group delay +I, phase -I. Empirical neutral delay 2.43 exp(-h/8500)/sqrt(sin(el)^2+0.002) m. No measured weather, multipath or scintillation.',
                waveform='Continuous K=7 171/133 octal. CM first, CL second. Linear code and carrier interpolation per 20 ms. Boxcar code aperture [n,n+1), midpoint carrier. Fixed per-SV total C/N0 = 50+4 sin(initial elevation)+cn0_offset_db dB-Hz. Independent PCG64 noise per absolute block.',
                sha256={p.name:digest(p) for p in (path, out/'truth.csv', out/'propagation.csv')},
                elapsed_s=time.monotonic()-begin)
    save(out/'scenario.json', info)
    print(info['sha256'], flush=True)


def statistics(values):
    a = np.asarray(values, dtype=float)
    require(np.isfinite(a).all(), 'Non-finite estimated value')
    return dict(mean=float(a.mean()), rms=float(np.sqrt(np.mean(a*a))),
                median_abs=float(np.median(abs(a))), p95_abs=float(np.percentile(abs(a), 95)),
                max_abs=float(max(abs(a))))


def timing_errors(folder, out, rows):
    """Map code origins back to SV time using only the generator's forward model."""
    model = ref.read_csv(folder/'propagation.csv')
    observed = ref.read_csv(out/'observations.csv')
    errors, starts = [], {}
    for prn in PRNS:
        sv = [r for r in model if int(r['prn']) == prn]
        x = np.array([int(r['sample']) for r in sv])
        delay = np.array([float(r['code_delay_samples']) for r in sv])
        # Symmetric phase derivative on the independent 200 ms diagnostics grid.
        hz = np.gradient([float(r['carrier_cycles']) for r in sv], .2, edge_order=2)
        channel = [r for r in observed if int(r['prn']) == prn]
        require([r['sample'] for r in channel] == [r['sample'] for r in rows], f'G{prn:02} epoch gaps')
        messages = set()
        for r in channel:
            end, origin = int(r['sample']), float(r['symbol_sample'])
            # Last complete 20 ms symbol, expressed relative to the file start.
            block = (int(T0*FS) + end - np.interp(end, x, delay)) // N - 1
            offset = int(block)*N - int(T0*FS)
            phase_error = origin - np.interp(origin, x, delay) - offset
            frequency_error = float(r['doppler_hz']) - np.interp(origin + N/2, x, hz)
            cl_match = r['cl'] == 'true' and int(r['cl_phase']) == int(block) % 75
            errors.append(dict(sample=end, prn=prn, cm=r['cm'], cl_match=cl_match,
                               code_error_samples=phase_error, doppler_error_hz=frequency_error))
            if r['type']:
                tow, mt = int(r['next_tow_s']), int(r['type'])
                messages.add((mt, tow))
                start = float(r['frame_start'])
                starts[prn, tow] = start - np.interp(start, x, delay) - (tow - 12 - T0)*FS
        require(messages == {(10,116172), (11,116184), (30,116196)}, f'G{prn:02} CNAV: {messages}')
    ref.write_csv(out/'timing-errors.csv', errors)
    return dict(rows=len(errors), cm_locked=sum(e['cm']=='true' for e in errors),
                cl_phase_matches=sum(e['cl_match'] for e in errors), frames=len(starts),
                frame_error_samples=statistics(list(starts.values())),
                code_error_samples=statistics([e['code_error_samples'] for e in errors]),
                doppler_error_hz=statistics([e['doppler_error_hz'] for e in errors]))


def finite_rows(rows, name, text=()):
    for i, row in enumerate(rows, 2):
        require(None not in row and None not in row.values(), f'{name}:{i} incomplete row')
        for key, value in row.items():
            if value and key not in text:
                require(math.isfinite(float(value)), f'{name}:{i} non-finite {key}')


def strict_check(rows, observations, timing):
    samples = list(range(FS//5, FS*DURATION+1, FS//5))
    require([int(r['sample']) for r in rows] == samples, 'Expected 270 consecutive 200 ms epochs')
    fixes = [r for r in rows if r['status'] == 'fix']
    require([int(r['sample']) for r in fixes] == samples[214:],
            'Expected 56 continuous fixes from 43.0 to 54.0 s')
    finite_rows(rows, 'epochs', ('status', 'prns'))
    finite_rows(observations, 'observations', ('cm', 'cl', 'used'))
    for r in rows:
        require(r['status'] in ('tracking', 'cnav', 'fix') and int(r['cm']) == int(r['cl']) == 8,
                f"Incomplete tracking at sample {r['sample']}")
        if r['status'] == 'fix':
            require(all(r.values()) and int(r['n']) == 8 and sorted(map(int, r['prns'].split())) == list(PRNS),
                    f"Incomplete eight-SV fix at sample {r['sample']}")
    require(len(observations) == timing['rows'] == timing['cm_locked'] == timing['cl_phase_matches'] == 2160,
            'Expected 2160 CM locks and matching CL phases')
    require(int(rows[-1]['frames']) == timing['frames'] == 24, 'Expected 24 CNAV frames')
    # timing_errors already checks the complete sample grid and MT10/11/30 for each PRN.
    for r in observations:
        used = int(r['sample']) >= 43*FS
        require(r['used'] == ('true' if used else 'false') and (not used or
                (int(r['frames']) == 3 and all(r.values()))),
                f"Incomplete observation for PRN {r['prn']} at sample {r['sample']}")


def verify(folder, out, binary, strict=False):
    info = json.loads((folder/'scenario.json').read_text())
    require((info['week'], info['start_sow'], info['duration_s'], info['sample_rate_hz']) ==
            (WEEK, T0, DURATION, FS), 'Unexpected truth time base')
    iq = folder/'L2C.dat'
    for path in (iq, folder/'truth.csv', folder/'propagation.csv'):
        require(digest(path) == info['sha256'][path.name], f'Changed input: {path}')
    truth_rows = ref.read_csv(folder/'truth.csv')
    if strict:
        finite_rows(truth_rows, 'truth')
        model = ref.read_csv(folder/'propagation.csv')
        finite_rows(model, 'propagation')
        require([(int(r['prn']), int(r['sample'])) for r in model] ==
                [(p, i) for p in PRNS for i in range(0, FS*DURATION+1, FS//5)], 'Incomplete propagation grid')
    truth = {int(r['sample']):r for r in truth_rows}
    require(len(truth_rows) == len(truth), 'Duplicate truth samples')
    require(list(truth) == list(range(0, FS*DURATION+1, N)), 'Missing truth samples')
    argv = [str(binary), str(iq), str(out/'observations.csv')]
    sha = digest(binary)
    if binary == FROZEN:
        require(sha == 'db16863965dccb118be83d9a3c7f3ed47a14ef074b5a008699b4e1394c722e0b',
                'Wrong round-four executable')
    save(out/'command.json', dict(argv=argv, binary_sha256=sha, inputs=info['sha256'], strict=strict))
    begin = time.monotonic()
    with (out/'epochs.csv').open('x') as stdout, (out/'receiver.log').open('x') as stderr:
        subprocess.run(argv, cwd=out, stdout=stdout, stderr=stderr, check=True,
                       env=dict(PATH='/usr/bin:/bin', HOME=str(out), TMPDIR=str(out)))
    elapsed = time.monotonic()-begin
    require(digest(binary) == sha and digest(iq) == info['sha256'][iq.name], 'Binary or IQ changed')
    rows = ref.read_csv(out/'epochs.csv')
    summary = dict(binary_sha256=sha, iq_sha256=info['sha256'][iq.name], elapsed_s=elapsed,
                   seed=info['seed'], cn0_offset_db=info.get('cn0_offset_db', 0.), strict=strict,
                   epochs=len(rows), fixes=sum(r.get('status') == 'fix' for r in rows),
                   final_epoch=rows[-1] if rows else None)
    try:
        require(rows and int(rows[-1]['processed_samples']) == FS*DURATION, 'Incomplete file processing')
        evaluate(folder, out, rows, truth, summary)
        if strict:
            strict_check(rows, ref.read_csv(out/'observations.csv'), summary['timing'])
        summary['passed'] = True
    except Exception as exc:
        summary.update(passed=False, error=str(exc))
        raise
    finally:
        save(out/'summary.json', summary)
        print(json.dumps(summary, indent=2))


def evaluate(folder, out, rows, truth, summary):
    errors = []
    for row in rows:
        if row['status'] != 'fix':
            continue
        sample = int(row['sample'])
        known = truth[sample]
        def difference(keys):
            return np.array([float(row[k])-float(known[k]) for k in keys.split()])
        dx = difference('x_m y_m z_m')
        dv = difference('vx_mps vy_mps vz_mps')
        lat, lon, _ = ref.geodetic([float(known[k]) for k in ('x_m','y_m','z_m')])
        east, north, up = ref.enu(lat, lon) @ dx
        dt = (int(row['gps_week'])-int(known['gps_week']))*604800 + float(row['gps_sow'])-float(known['gps_sow'])
        errors.append(dict(sample=sample, file_s=sample/FS, gps_week=known['gps_week'], gps_sow=known['gps_sow'],
                           prns=row['prns'], east_m=east, north_m=north, up_m=up,
                           horizontal_m=math.hypot(east,north), position_m=np.linalg.norm(dx),
                           vx_mps=dv[0], vy_mps=dv[1], vz_mps=dv[2], velocity_mps=np.linalg.norm(dv), gps_ns=dt*1e9))
    if errors:
        ref.write_csv(out/'errors.csv', errors)
        summary.update(first_fix_s=errors[0]['file_s'], last_fix_s=errors[-1]['file_s'],
                       eight_sv_fixes=sum(sorted(map(int,r['prns'].split())) == list(PRNS) for r in errors),
                       after_first_missing=sum(r['status']!='fix' for r in rows
                                               if int(r['sample']) >= errors[0]['sample']),
                       metrics={k:statistics([r[k] for r in errors]) for k in
                                ('east_m','north_m','up_m','horizontal_m','position_m','velocity_mps','gps_ns')})
        summary['timing'] = timing_errors(folder, out, rows)
    require(errors, 'No PVT fixes')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    gen = sub.add_parser('generate')
    gen.add_argument('--workers', type=int, default=8)
    gen.add_argument('--seed', type=int, default=SEED, help='PCG64 noise seed')
    gen.add_argument('--cn0-offset-db', type=float, default=0., help='Shift all SV powers in dB at fixed noise sigma')
    test = sub.add_parser('verify')
    test.add_argument('--input', type=Path, required=True)
    test.add_argument('--binary', type=Path, default=FROZEN)
    test.add_argument('--strict', action='store_true', help='Require the full 270-epoch eight-SV acceptance set')
    for cmd in (gen, test):
        cmd.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    require(Path.cwd() == ROOT and SIM.resolve() == SIM and SIM in out.parents,
            f'Run at repository root with new output below {SIM}')
    out.mkdir(parents=True, exist_ok=False)
    if args.action == 'generate':
        generate(out, args.workers, args.seed, args.cn0_offset_db)
    else:
        folder = args.input.resolve(strict=True)
        require(SIM in folder.parents, 'Expected synthetic input below sim/')
        verify(folder, out, args.binary.resolve(strict=True), args.strict)


if __name__ == '__main__':
    main()
