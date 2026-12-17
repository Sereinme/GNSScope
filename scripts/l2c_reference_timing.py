"""Offline S4 CM midpoint-to-leading-edge audit. Run from the repository root.

The primary clock transfer uses only the S4 sequence of fractional code peaks.
The frequency alternative and split-IQ measurement check the scale and sign.
The exported receiver enters only after all timing arrays have been computed.
"""
import argparse
import json
import math
from pathlib import Path

import numpy as np

import l2c_accuracy as accuracy
import s4_reference_compare as check
from l2c_accuracy import require
from s1_signals import replicas
from s4_reference import BASE, FS, IQ, N, RF, read_csv
from s4_reference_pvt import C, channels, enu, geodetic, solve, write_csv


ROOT = Path('target/rc070/round5/timing')
METHODS = ('s4', 'code_slope', 'doppler')
WINDOW = 51  # 50 symbol spacings, one second, offline just like the S4 fit


def slope_shift(samples):
    """Measure delay change per block in samples and undo half of that change."""
    lag = samples - N * np.arange(len(samples))
    x = np.arange(WINDOW) - WINDOW // 2
    windows = np.lib.stride_tricks.sliding_window_view(lag, WINDOW)
    # At either end use the nearest complete window. Never wrap the code lag.
    slopes = (windows @ x) / (x @ x)
    return -.5 * np.pad(slopes, WINDOW // 2, mode='edge')


def doppler_shift(hz):
    # Positive baseband rotation shortens the observed period to N/(1+fd/RF).
    # The static local replica spans the nominal period. Its correlation peak
    # is displaced by half the difference of received and nominal periods.
    return .5 * N * hz / (RF + hz)


def half_lags(columns):
    """Two signed CM delay observations, with ±2 samples of tap offset."""
    early = columns[:, :10].sum(axis=1)
    late = columns[:, 4:14].sum(axis=1)
    # For a rectangular ten-sample pulse, the two noiseless amplitudes are
    # 8-d and 8+d. Project out the arbitrary common carrier and data sign.
    return 8 * ((late - early) / (late + early)).real


def controls():
    """Build continuous triangular correlations from independently timed chips."""
    cases = []
    for hz in (-3000., 0., 3000.):
        # One period has 10230 CM chips. Place their leading edges on the
        # received clock, then integrate rectangular pulse overlap at each tap.
        period = FS / (50 * (1 + hz / RF))
        first = 10_000.25 + np.arange(101) * period
        u = (np.arange(10230) + .5) / 10230
        d = (u * period - u * N).reshape(2, -1)
        mid = first + d.mean()
        correction = slope_shift(mid)
        np.testing.assert_allclose(mid + correction, first, rtol=0, atol=1e-8)
        np.testing.assert_allclose(mid + doppler_shift(hz), first, rtol=0, atol=1e-8)
        # Positive Doppler must move the reference sample and its pseudorange
        # later/larger. A whole-window correction is twice the expected shift.
        expected = {-3000.: -.25, 0.: 0., 3000.: .25}[hz]
        np.testing.assert_allclose(correction, expected, atol=1e-6, rtol=0)
        left = np.arange(20) - 2
        overlap = np.clip(np.minimum(left + 1, d[..., None] + 10)
                          - np.maximum(left, d[..., None]), 0, 1).sum(axis=1)
        for sign in (-1, 1):
            a, b = half_lags(sign * np.exp(.7j) * overlap)
            np.testing.assert_allclose(a - b, correction, rtol=0, atol=1e-8)
        np.testing.assert_allclose(slope_shift(mid + 12345), correction, atol=1e-8)
        cases.append(dict(hz=hz, period_samples=period, shift_samples=correction[50],
                          early_half_minus_late_half_samples=a-b,
                          reference_range_shift_m=correction[50]*C/FS))
    return cases


def split_iq(raw, chips, center, hz):
    # IQ samples in CM/CL pairs, starting two samples before each CM slot.
    # Mix at chip centers. Both tap offsets use the same complex rotation.
    iq = raw[center-2:center+N-2].astype('f').view('F').reshape(2, -1, 20)
    local = chips * np.exp((-2j*np.pi*hz/FS) * np.arange(0, N, 20))
    sums = np.einsum('ijk,ij->ik', iq, local.astype('F').reshape(2, -1))
    a, b = half_lags(sums.astype(complex))
    # The two centroids are separated by 10 ms. Their difference measures
    # exactly the delay change needed to go from 10 ms back to 0 ms.
    return float(a), float(b)


def references(folder, iq, out):
    meta = json.loads((folder/'availability.json').read_text())
    require(check.digest(iq) == meta['sha256'] and iq.stat().st_size == check.END*2,
            'wrong IQ for this S4 reference')
    raw = np.memmap(iq, mode='r', dtype='i1').reshape(-1, 2)
    codes = replicas(False)[:, ::2]
    banks = {'s4': channels(folder), 'code_slope': {}, 'doppler': {}}
    shifts, split, per_sv = [], [], {}
    for sv, (e, s) in banks['s4'].items():
        track = read_csv(folder/f'{sv}_track.csv')
        hz = np.array([float(r['doppler_hz']) for r in track])
        ds, df = slope_shift(s), doppler_shift(hz)
        for method, delta in [('code_slope', ds), ('doppler', df)]:
            require(np.all(np.diff(s + delta) > 0), f'{sv}: invalid corrected arc')
            banks[method][sv] = e, s + delta
        for k, sample in enumerate(s):
            shifts.append(dict(sv=sv, block=k, s4_sample=sample, s4_hz=hz[k],
                               code_shift_samples=ds[k], doppler_shift_samples=df[k],
                               start_sample=sample+ds[k]))
        # The noisy half-window estimates are a diagnostic, never a fit input.
        errors = []
        for k in range(len(s)):
            center = int(track[k]['sample'])
            a, b = split_iq(raw, codes[int(sv[1:])-1], center, hz[k])
            errors.append(a-b-ds[k])
            split.append(dict(sv=sv, block=k, center_sample=center, first_lag=a, second_lag=b,
                              iq_shift_samples=a-b, code_shift_samples=ds[k],
                              doppler_shift_samples=df[k], iq_minus_code_samples=errors[-1]))
        per_sv[sv] = dict(code_mean_samples=float(ds.mean()), doppler_mean_samples=float(df.mean()),
                          code_minus_doppler_samples=check.stats(ds-df),
                          iq_mean_samples=float(np.mean(ds+errors)),
                          iq_minus_code_samples=check.stats(errors))
    write_csv(out/'shifts.csv', shifts)
    write_csv(out/'split_iq.csv', split)
    return banks, per_sv


def split_check(evidence):
    # Half-window estimates share the same data as the S4 peaks. Test the
    # predicted sign and scale across SV means without fitting a coefficient.
    measured = np.array([r['iq_mean_samples'] for r in evidence.values()])
    predicted = np.array([r['code_mean_samples'] for r in evidence.values()])
    alternatives = dict(zero=0, reversed=-1, half_window=1, whole_window=2)
    rms = {k: float(np.sqrt(np.mean((measured-factor*predicted)**2)))
           for k, factor in alternatives.items()}
    require(np.all(measured*predicted > 0), 'IQ and S4 code drift disagree in sign')
    require(all(rms['half_window'] < v for k, v in rms.items() if k != 'half_window'),
            'IQ split does not support the expected centroid')
    return rms


def snapshots(banks, samples):
    # Keep the S4 tag, SV frame anchors, CEI, atmosphere and solver fixed.
    # Recompute transmit time, satellite position, clock and solution from
    # each bank. A delay correction cannot simply be added to solved XYZ.
    origin = math.ceil(np.median([e['block0_sv_s']-s[0]/FS for e, s in banks['s4'].values()]))
    result = {}
    for method, bank in banks.items():
        last = min(s[-1] for _, s in bank.values())
        for t in samples:
            require((t > last) == (t == check.END), f'{method}: boundary changed at {t}')
            obs = check.reference_obs(bank, t, origin, t == check.END)
            fix = solve(obs, True)[0]
            result[method, t] = check.xyz(fix), {r['sv']: r['raw_m'] for r in obs}
    return result


def evaluate(run, reference, out, epochs, iq):
    paths = (run/'epochs-4.csv', run/'obs-4.csv', run/'compare')
    # Rerun the unchanged strict comparison, including input hashes and the
    # exported sigma-weighted and unit-weight closure. Writes only to out.
    fixes, obs, old, ranges, closure, report = accuracy.load(paths, reference, out)
    require([r['sample'] for r in fixes] == epochs, 'epoch mismatch')
    vectors, codes = [], []
    for fix in fixes:
        t = fix['sample']
        row = closure[str(t),]
        wls, ols = (accuracy.coordinates(row, p) for p in ('wls_', 'ols_'))
        program = check.xyz(fix)
        for method in METHODS:
            ref, raw = iq[method, t]
            tags = dict(method=method, sample=t, tail=int(t == check.END))
            terms = accuracy.decompose(program, wls, ols, ref)
            rotation = enu(*geodetic(ref)[:2])
            terms.update(accuracy.vector('weighted', wls-ref, rotation))
            terms.update(accuracy.vector('ref_shift', ref-iq['s4', t][0], rotation))
            vectors.append(dict(**tags, **terms))
            diff = [obs[t, int(sv[1:])]['pseudorange_m']-raw[sv] for sv in accuracy.SV]
            common = float(np.mean(diff))
            if method == 's4':
                np.testing.assert_allclose(ref, accuracy.coordinates(old[str(t),], 'ref_'),
                                           atol=1e-6, rtol=0)
            for sv, delta in zip(accuracy.SV, diff):
                if method == 's4':
                    require(abs(delta-common-ranges[str(t), sv]['centered_range_m']) < 1e-6,
                            f'{sv} {t}: original range mismatch')
                codes.append(dict(**tags, sv=sv, iq_raw_m=raw[sv],
                                  iq_shift_m=raw[sv]-iq['s4', t][1][sv],
                                  common_m=common, centered_code_m=delta-common))
    write_csv(out/'vectors.csv', vectors)
    write_csv(out/'codes.csv', codes)
    for method in METHODS:
        report[method] = {}
        for part, tail in [('interior', 0), ('tail', 1)]:
            v, c = ([r for r in table if r['method'] == method and r['tail'] == tail]
                    for table in (vectors, codes))
            require(len(v) == (1 if tail else 333) and len(c) == 8*len(v), 'coverage mismatch')
            stats = accuracy.summarize(v, ('method',))
            stats['centered_code_m'] = check.stats([r['centered_code_m'] for r in c])
            report[method][part] = stats
            print(run.name, method, part, len(v), len(c),
                  *(f'{stats[k]["p95_abs"]:.6f}' for k in COLUMNS), flush=True)
    return report


COLUMNS = ('centered_code_m', 'total_3d_m', 'weighted_3d_m', 'input_model_3d_m',
           'weight_3d_m', 'program_wls_3d_m', 'ref_shift_3d_m')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, default=BASE)
    parser.add_argument('--iq', type=Path, default=IQ)
    parser.add_argument('--before', type=Path, default=BASE.parent/'final')
    parser.add_argument('--after', type=Path, default=ROOT.parent/'tracking-only')
    parser.add_argument('--out', type=Path, required=True, help='new directory under round5/timing')
    args = parser.parse_args()
    tests = controls()
    require(args.out.resolve().is_relative_to(ROOT.resolve()), 'output must be under round5/timing')
    args.out.mkdir(parents=True, exist_ok=False)
    banks, evidence = references(args.reference, args.iq, args.out)
    samples = [*range(216*(FS//5), check.END, FS//5), check.END]
    iq = snapshots(banks, samples)
    summary = dict(controls=tests, reference_checks=evidence,
                   split_iq_sv_mean_rms_samples=split_check(evidence),
                   sources={p.name: check.digest(p) for p in map(Path, [__file__, accuracy.__file__,
                            check.__file__, Path(__file__).with_name('s4_reference.py'),
                            Path(__file__).with_name('s4_reference_pvt.py'),
                            Path(__file__).with_name('s1_signals.py'), args.reference/'manifest.sha256'])},
                   iq_sha256=json.loads((args.reference/'availability.json').read_text())['sha256'],
                   methods=dict(s4='original S4', code_slope='primary: -0.5 times local S4 lag slope, 51 blocks',
                                doppler='cross-check: +0.5 N fd/(RF+fd) from S4 CM halves',
                                split_iq='CM +/-2 taps, first minus second half lag every block, diagnostic only',
                                comparison='DUT minus unweighted IQ LS. Center over eight raw code differences per epoch.',
                                vectors='total = program_wls + weight (WLS-OLS) + input_model (OLS-IQ). weighted = WLS-IQ. ref_shift = IQ-original IQ.',
                                tail='EOF extrapolation only. Code p95_abs over eight SVs, vector norms at one epoch.'))
    print('run method part epochs ranges p95_abs:', *COLUMNS, flush=True)
    for name, run in [('before', args.before), ('after', args.after)]:
        summary[name] = evaluate(run, args.reference, args.out/name, samples, iq)
    with (args.out/'summary.json').open('x') as f:
        json.dump(summary, f, allow_nan=False, indent=2)


if __name__ == '__main__':
    main()
