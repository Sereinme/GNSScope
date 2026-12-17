"""Offline LabSat L2C pilot audit. Run from the GNSScope root with Python 3.12 and NumPy.

../Competition/b04-v25/.venv/bin/python -B scripts/l2c_pilot_check.py \
    --symbols target/rc070/round4/final/symbols.csv --out target/rc070/round5/pilot/baseline

Optionally pass --cl-carrier for the diagnostic CSV from the same l2c_tracking run.
One row per independent CM interval, including CL acquisition. Phases are cycles.
Exported counter errors can be detected. This cannot certify absence of physical slips.
"""

import argparse
import ast
import csv
import hashlib
import json
import os
import resource
import sys
import time
import traceback
from pathlib import Path

for key in ('OPENBLAS_NUM_THREADS', 'VECLIB_MAXIMUM_THREADS', 'OMP_NUM_THREADS', 'MKL_NUM_THREADS'):
    os.environ[key] = '1'

import numpy as np

HERE = Path(__file__).resolve()
ROOT = HERE.parents[1]
BASE = ROOT / 'target/rc070'
OUT = BASE / 'round5/pilot'
REF = BASE / 'round4/reference'
IQ = ROOT / 'data/labsat4/File_L2C.dat'
POCKET = BASE / 'signals/pocket.py'
PIN = {
    IQ: 'bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c',
    POCKET: '5d7ebdb0fd2877def070521d5ef8d6eeb236cee6ee4324b5d6cbc59a73aa6200',
    REF / 'manifest.sha256': '50999353eed4b0ed7b90905cac19aff4d9f48f140fdd5980552458f4797084cb',
}
FS, N, CHIPS, BATCH = 10_230_000, 204_600, 10_230, 12
CENTER = (N-1)/2
SV = (3, 10, 25, 26, 28, 29, 31, 32)
TAU = 2*np.pi
# Steady ramp approximation for the round-four loop. With slope a and interval T,
# .52*phase_error = (f_true - f_updated + .5*a*T)*T (cycles), and
# a*T = .075*phase_error/T + .015*(f_true - f_updated + a*T).
# This is the effective lag for the forward interval, including its half-step.
LAG = (N/FS)*(1-.015/2)/(.075/.52+.015)
LIMIT = dict(timing_samples=1.5, step_samples=1.5, power_min=16., margin_min=2.5,
             coherence_min=.60, half_cycles=.16, relative_cycles=.125, adjacent_cycles=.125,
             raw_adjacent_cycles=.20, one_second_cycles=.25, doppler_step_hz=1., doppler_error_hz=5.)
CARRIER_LIMIT = dict(count_cycles=.04, step_cycles=.04, split_hz=6., step_minus_split_cycles=.20,
                     # CSV rounding: 6 decimals in Hz and 9 in cycles, over ~20 ms.
                     csv_consistency_cycles=1.25e-8)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def csv_rows(path):
    with path.open(newline='', encoding='utf-8-sig') as f:
        reader = csv.DictReader(f, strict=True)
        require(reader.fieldnames and len(set(reader.fieldnames)) == len(reader.fieldnames), f'{path}: header')
        for r in reader:
            require(None not in r and None not in r.values(), f'{path}:{reader.line_num}: malformed row')
            yield r


def pocket_codes():
    # Only execute the pinned L2 generator and its two local seed tables. No imports or fetch path.
    source = POCKET.read_bytes()
    require(hashlib.sha256(source).hexdigest() == PIN[POCKET], 'PocketSDR digest mismatch')
    env = dict(np=np, L2CM={}, L2CL={})
    for node in ast.parse(source).body:
        if ((isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
             and node.targets[0].id in ('CHIP', 'L2CM_R_init_1', 'L2CL_R_init_1')) or
                (isinstance(node, ast.FunctionDef) and node.name in
                 ('gen_code_L2CM', 'gen_code_L2CL', 'gen_code_L2C', 'mod_code'))):
            exec(compile(ast.Module([node], []), str(POCKET), 'exec'), env)
    codes = {}
    for prn in SV:
        cm, cl = env['gen_code_L2CM'](prn), env['gen_code_L2CL'](prn)
        require(not cm[1::2].any() and not cl[::2].any(), 'PocketSDR TDM order')
        codes[prn] = (cm[::2].astype('f'), cl[1::2].reshape(75, CHIPS).astype('f'))
    return codes


def centered(x, width):
    # Symmetric in the interior. Clip at file boundaries rather than fabricating samples.
    i = np.arange(len(x))
    lo, hi = np.maximum(0, i-width//2), np.minimum(len(x), i+width//2+1)
    total = np.r_[0., np.cumsum(x)]
    return (total[hi]-total[lo])/(hi-lo)


def reference(prn, manifest):
    paths = [REF / f'G{prn:02}_{k}.csv' for k in ('track', 'frames')]
    for p in paths:
        require(sha(p) == manifest[str(p.relative_to(ROOT))], f'Changed reference {p}')
    track, frames = (list(csv_rows(p)) for p in paths)
    block = np.arange(len(track))
    require(np.array_equal(block, [int(r['block']) for r in track]), 'CM reference gap')
    anchor = int(frames[0]['block'])
    for j, frame in enumerate(frames):
        k = int(frame['block'])
        require(k == anchor+600*j and int(frame['prn']) == prn and int(frame['crc_remainder']) == 0
                and frame['sample'] == track[k]['sample'] and k+600 <= len(track), f'G{prn:02}: CNAV anchor')
    frac = np.array([float(r['fractional_sample']) for r in track])
    start = np.array([int(r['sample']) for r in track])
    require(start[-1]+N <= IQ.stat().st_size//2 < start[-1]+2*N, 'Incomplete reference coverage')
    raw_hz = np.array([float(r['doppler_hz']) for r in track])
    hz = centered(raw_hz, 11)
    t = (frac+CENTER)/FS
    phase = np.r_[0., np.cumsum(np.diff(t)*(hz[1:]+hz[:-1])/2)]
    sign = np.cumprod([1-2*int(r['polarity_change']) for r in track])
    return dict(start=start, frac=frac, t=t, hz=hz, raw_hz=raw_hz, phase=phase, sign=sign,
                expected=(block-anchor) % 75, anchor=anchor, frames=len(frames))


def correlate(prefix, base, ref, codes, sl):
    cm, cl = codes
    start, frac = ref['start'][sl], ref['frac'][sl]
    expected = ref['expected'][sl]
    # Each TDM slot sums ten signed complex samples. Mix at the slot midpoint,
    # retaining the fractional code origin when referring both prompts to one time.
    slots = np.empty((len(start), CHIPS*2), 'F')
    for row, origin in zip(slots, start-base):
        edges = prefix[origin:origin+N+1:10]
        np.subtract(edges[1:], edges[:-1], out=row)
    hz = ref['hz'][sl]
    cycles = (20*np.arange(CHIPS) + 4.5-CENTER + (start-frac)[:, None])*(hz[:, None]/FS)
    cycles += (ref['phase'][sl] % 1)[:, None]
    angle = -TAU*cycles
    osc = np.empty_like(cycles, dtype='F')
    np.cos(angle, out=osc.real)
    np.sin(angle, out=osc.imag)
    data = np.einsum('ij,ij,j->i', slots[:, ::2], osc, cm, dtype='D')
    pilot = slots[:, 1::2]*osc
    pilot *= np.exp(-1j*TAU*10*hz/FS)[:, None]
    # All 75 hypotheses at every epoch, independent of the exported lock and index.
    power = (pilot.real.copy() @ cl.T)**2 + (pilot.imag.copy() @ cl.T)**2
    winner = power.argmax(axis=1)
    power[np.arange(len(start)), expected] = 0
    other = power.max(axis=1)
    noise = np.sum(abs(pilot)**2, axis=1, dtype='d')
    halves = (pilot*cl[expected]).reshape(len(start), 2, -1).sum(axis=2, dtype='D')
    return dict(cm=data, left=halves[:, 0], right=halves[:, 1], noise=noise, other=other, winner=winner)


def measure(refs, codes):
    count = len(refs[SV[0]]['start'])
    require(all(len(r['start']) == count for r in refs.values()), 'Unequal reference lengths')
    parts = {k: [] for k in SV}
    with IQ.open('rb') as f:
        for i in range(0, count, BATCH):
            sl = slice(i, i+BATCH)
            base = min(r['start'][i] for r in refs.values())
            end = max(r['start'][sl][-1] for r in refs.values()) + N
            f.seek(int(base)*2)
            raw = np.fromfile(f, dtype='i1', count=int(end-base)*2)
            require(raw.size == (end-base)*2, 'Short IQ read')
            # Prefix sums are exact for integral components below the float32 integer limit.
            prefix = np.empty(end-base+1, 'F')
            prefix[0] = 0
            prefix[1:].view('f')[:] = raw
            prefix.cumsum(out=prefix)
            components = prefix.view('f')
            require(components.min() > -2**24 and components.max() < 2**24, 'Slot accumulator precision')
            for k in SV:
                parts[k].append(correlate(prefix, base, refs[k], codes[k], sl))
            del components, prefix, raw
            if i % (80*BATCH) == 0:
                print(f'IQ {i}/{count}', flush=True)
    return {k: {name: np.concatenate([p[name] for p in batches]) for name in batches[0]}
            for k, batches in parts.items()}


def symbols(path):
    rows = {k: [] for k in SV}
    for line, r in enumerate(csv_rows(path), 2):
        sv = int(r['prn'])
        require(sv in rows, f'{path}:{line} unexpected PRN {sv}')
        require(all(r[k] in ('true', 'false') for k in ('locked', 'cl_locked')), f'{path}:{line} lock flags')
        rows[sv].append((float(r['sample']), float(r['soft']), float(r['doppler_hz']), r['locked'] == 'true',
                         r['cl_locked'] == 'true', int(r['cl_phase']) if r['cl_phase'] else -1, int(r['segment'])))
    dtype = [('sample', 'd'), ('soft', 'd'), ('hz', 'd'), ('cm', '?'), ('cl', '?'), ('index', 'i4'), ('arc', 'i8')]
    return {k: np.array(v, dtype=dtype) for k, v in rows.items()}


def align(s, r):
    for k in ('sample', 'soft', 'hz'):
        require(np.isfinite(s[k]).all(), f'Nonfinite {k}')
    n = len(r['start'])
    block = np.rint((s['sample']-r['frac'][0])/N).astype('i8')
    bad = np.flatnonzero(block != np.arange(len(s)))
    if len(bad) or len(s) != n:
        i = int(bad[0]) if len(bad) else min(n, len(s))
        got = int(block[i]) if i < len(s) else 'EOF'
        raise ValueError(f'Symbol gap, duplicate or reordering at block {i}, got {got}, count {len(s)}/{n}')


def carriers(path):
    rows = {k: [] for k in SV}
    for line, row in enumerate(csv_rows(path), 2):
        prn = int(row['prn'])
        require(prn in rows, f'{path}:{line} unexpected PRN {prn}')
        step = row['step_minus_split_cycles']
        rows[prn].append((int(row['segment']), float(row['sample']), float(row['center_sample']),
                          float(row['origin_sample']), float(row['cycles']), float(row['split_hz']),
                          bool(step), float(step) if step else 0.))
    dtype = [('segment', 'i8'), ('sample', 'd'), ('center_sample', 'd'), ('origin_sample', 'd'),
             ('cycles', 'd'), ('split_hz', 'd'), ('has_step', '?'), ('step_minus_split_cycles', 'd')]
    return {k: np.array(v, dtype=dtype) for k, v in rows.items()}


def match_carrier(s, c):
    # This pinned recording has one continuous tracking arc per satellite. The
    # third consecutive pilot is the first verified one. Never infer a new arc
    # from the counter resetting, or silently join on the intersection of rows.
    blocks = np.flatnonzero(s['cl'])
    require(np.array_equal(blocks, np.arange(2, len(s))), 'Unexpected CL acquisition or verification gap')
    require(len(c) == len(blocks), f'Carrier rows {len(c)}, expected {len(blocks)}')

    def check(bad, field):
        idx = np.flatnonzero(bad)
        if idx.size:
            raise ValueError(f'Carrier {field} at block {blocks[idx[0]]} ({len(idx)} errors)')

    for key in c.dtype.names:
        check(~np.isfinite(c[key]), 'nonfinite '+key)
    check(c['sample'] != s['sample'][blocks], 'sample mismatch')
    check((c['segment'] != s['arc'][blocks]) | (c['segment'] != 0), 'segment mismatch')
    center = c['center_sample']
    # channel.rs measures before the DLL update. Reconstruct the predicted
    # leading edge from the previous exported symbol, not the current estimate.
    prev = s[blocks-1]
    predicted = prev['sample'] + N*(1-prev['hz']/1_227_600_000.)
    start = center-(N/2+4.5)
    # Allow rounding uncertainty only at a half-sample tie in the 6-decimal export.
    check((start != np.floor(start)) | (abs(start-predicted) > .5000008), 'center_sample mismatch')
    check(c['origin_sample'] != center[0], 'origin_sample mismatch')
    check(c['has_step'] != (blocks != blocks[0]), 'missing or extra step_minus_split_cycles')
    require(c['cycles'][0] == 0., 'Carrier nonzero initial count')
    return blocks


def compare_carrier(s, c, r, fields):
    b = match_carrier(s, c)
    center = c['center_sample']
    # The IQ mixer reports phase at fractional CM time + (N-1)/2, whereas CL
    # slot centers average start + N/2 + 4.5. Transport with independent CM Hz.
    offset = center-(r['frac'][b]+CENTER)
    correction = r['hz'][b]*offset/FS
    lifted = fields['cl_phase_lifted'][b]+correction
    reference_count = lifted-lifted[0]
    cycles = c['cycles']
    error = cycles-reference_count
    step = np.diff(cycles)
    ref_step = np.diff(reference_count)
    step_error = step-ref_step
    split = c['split_hz']
    split_error = split-(r['hz'][b]+100*fields['half_cycles'][b])
    innovation = step-(split[1:]+split[:-1])*.5*np.diff(center)/FS
    consistency = innovation-c['step_minus_split_cycles'][1:]
    # No modulo reduction, per-row integer alignment or fitted trend removal.
    checks = dict(count_cycles=error, step_cycles=step_error, split_hz=split_error,
                  step_minus_split_cycles=innovation, csv_consistency_cycles=consistency)
    summary = dict(rows=len(c), links=len(step), segment=int(c['segment'][0]), first_block=int(b[0]),
                   origin_sample=float(center[0]), initial_iq_phase_cycles=float(lifted[0]),
                   center_offset_samples=stats(offset), center_correction_cycles=stats(correction),
                   last_cycles=float(cycles[-1]), last_iq_cycles=float(reference_count[-1]), errors={})
    for key, values in checks.items():
        blocks = b[-len(values):]
        summary[key] = dict(**stats(values), worst_block=int(blocks[np.argmax(abs(values))]))
        bad = blocks[abs(values) > CARRIER_LIMIT[key]]
        if bad.size:
            summary['errors'][key] = dict(count=len(bad), first_blocks=bad[:8].tolist())
    columns = dict(carrier_center_sample=center, carrier_origin_sample=c['origin_sample'],
                   center_correction_cycles=correction, carrier_cycles=cycles, iq_cycles=reference_count,
                   count_error_cycles=error, carrier_step_cycles=step, iq_step_cycles=ref_step,
                   step_error_cycles=step_error, carrier_split_hz=split, split_error_hz=split_error,
                   step_minus_split_cycles=innovation, csv_consistency_cycles=consistency)
    return summary, {key: np.r_[np.full(len(s)-len(v), np.nan), v] for key, v in columns.items()}


def carrier_controls(s, c, r, fields):
    i = len(c)//2
    block = int(np.flatnonzero(s['cl'])[i])
    result = dict(block=block)
    for name, key, delta in [('missing', None, 0), ('misaligned', 'sample', 1), ('center', 'center_sample', 1),
                             ('origin', 'origin_sample', 1), ('segment', 'segment', 1), ('nonfinite', 'cycles', np.nan)]:
        modified = c.copy()
        if key is None:
            modified = np.delete(modified, i)
        else:
            modified[key][i] += delta
        try:
            match_carrier(s, modified)
        except ValueError as exc:
            result[name] = str(exc)
        else:
            raise ValueError(f'Accepted {name} carrier control')
    # Keep the redundant CSV diagnostic self-consistent. The independent IQ
    # comparison must still see the entire +1 tail and just one bad increment.
    modified = c.copy()
    modified['cycles'][i:] += 1
    modified['step_minus_split_cycles'][i] += 1
    summary, columns = compare_carrier(s, modified, r, fields)
    errors = summary['errors']
    require(errors['count_cycles']['count'] == len(c)-i and errors['count_cycles']['first_blocks'][0] == block
            and errors['step_cycles']['first_blocks'] == [block] and 'csv_consistency_cycles' not in errors,
            'Missed or mislocalized +1 cycle counter step')
    result['counter_step'] = dict(injected_cycles=1, count_error=float(columns['count_error_cycles'][block]),
                                  step_error=float(columns['step_error_cycles'][block]), detections=errors)
    return result


def stats(x):
    x = np.asarray(x, 'd')
    require(np.isfinite(x).all(), 'Nonfinite result')
    return dict(min=float(x.min()), max=float(x.max()), mean=float(x.mean()), rms=float(np.mean(x*x)**.5),
                abs_p99=float(np.percentile(abs(x), 99)), abs_max=float(abs(x).max()))


def analyze(s, r, z):
    align(s, r)
    n = len(s)
    cm = z['cm']*r['sign']
    cl = z['left']+z['right']
    power = abs(cl)**2
    snr = power/np.maximum(z['noise'], 1e-30)
    margin = power/np.maximum(z['other'], 1e-30)
    coherence = power/np.maximum(2*(abs(z['left'])**2+abs(z['right'])**2), 1e-30)
    half = np.angle(z['right']*z['left'].conj())/TAU
    # S4 polarity changes wipe the CM bits, with ONE sign ambiguity for the entire file.
    # Never rectify CL, square it, or resolve a fresh ambiguity at each symbol.
    polarity = np.sign(s['soft'])*r['sign']
    orientation = 1 if np.sum(polarity) >= 0 else -1
    relative = np.angle(cl*cm.conj())/TAU
    cm_step = np.angle(cm[1:]*cm[:-1].conj())/TAU
    cl_step = np.angle(cl[1:]*cl[:-1].conj())/TAU
    dt = np.diff(r['t'])
    # Absolute accumulated Doppler in cycles, with arbitrary common initial phase.
    # Retain the unwrapped differences between predictors: wrapping those again
    # would hide e.g. a single +50 Hz export error over one 20 ms interval.
    ref_step = np.diff(r['phase'])
    observed_step = ref_step+cl_step
    raw_step = dt*(r['raw_hz'][1:]+r['raw_hz'][:-1])/2
    raw_innovation = observed_step-raw_step
    t = (s['sample']+CENTER)/FS
    forward = np.r_[0., np.cumsum(np.diff(t)*s['hz'][:-1])]
    dut_phase = forward+(r['t']-t)*s['hz']
    dut_step = observed_step-np.diff(dut_phase)
    # Estimate only a slow slope from independent CM. Never fit jumps out of CL.
    slope = float(np.polyfit(r['t'], r['raw_hz'], 1)[0])
    corrected = dut_step-dt*slope*LAG
    integrated = np.r_[0., np.cumsum(corrected)]
    one_sec = integrated[50:]-integrated[:-50]
    phase = np.angle(cl)/TAU
    residual = phase[0]+np.r_[0., np.cumsum(cl_step)]
    mismatch = s['sample']-r['frac']
    step_error = np.diff(s['sample'])-N
    expected = r['expected']
    locked = s['cl']
    delta_hz = s['hz']-r['hz']
    errors = {}

    def flag(key, bad, offset=0):
        ids = np.flatnonzero(bad)+offset
        if ids.size:
            errors[key] = dict(count=len(ids), first_blocks=ids[:12].tolist())

    flag('timing', abs(mismatch) > LIMIT['timing_samples'])
    flag('symbol_spacing', abs(step_error) > LIMIT['step_samples'], 1)
    flag('arc_change', s['arc'] != 0)
    flag('cm_unlock', ~s['cm'])
    flag('cm_polarity', polarity != orientation)
    flag('cl_missing', ~locked & (np.arange(n) >= 2))
    flag('cl_index', np.where(locked, s['index'] != expected, s['index'] != -1))
    flag('cl_progression', locked[1:] & locked[:-1] & (np.diff(s['index']) % 75 != 1), 1)
    flag('wrong_peak', z['winner'] != expected)
    flag('weak', snr < LIMIT['power_min'])
    flag('ambiguous', margin < LIMIT['margin_min'])
    flag('incoherent', coherence < LIMIT['coherence_min'])
    flag('half_phase', abs(half) > LIMIT['half_cycles'])
    flag('cl_cm_phase', abs(relative) > LIMIT['relative_cycles'])
    flag('cl_adjacent', abs(cl_step) > LIMIT['adjacent_cycles'], 1)
    flag('cm_adjacent', abs(cm_step) > LIMIT['adjacent_cycles'], 1)
    flag('raw_adjacent', abs(raw_innovation) > LIMIT['raw_adjacent_cycles'], 1)
    flag('dut_adjacent', abs(dut_step) > LIMIT['adjacent_cycles'], 1)
    flag('dut_window', abs(one_sec) > LIMIT['one_second_cycles'], 50)
    flag('doppler_jump', abs(np.diff(s['hz'])) > LIMIT['doppler_step_hz'], 1)
    flag('doppler_disagreement', abs(delta_hz) > LIMIT['doppler_error_hz'])
    fields = dict(block=np.arange(n), ref_sample=r['frac'], sample=s['sample'], center_s=r['t'],
                  arc=s['arc'], cm_sign=r['sign'], soft=s['soft'], cl_locked=locked, exported_index=s['index'],
                  expected_index=expected, peak_index=z['winner'], power_ratio=snr, peak_margin=margin,
                  coherence=coherence, cl_i=cl.real, cl_q=cl.imag, half_cycles=half, cl_cm_cycles=relative,
                  raw_cm_hz=r['raw_hz'], filtered_cm_hz=r['hz'], dut_hz=s['hz'], cm_integral=r['phase'],
                  dut_integral=dut_phase, cl_phase_mod=phase, cl_phase_lifted=r['phase']+residual,
                  cl_adjacent=np.r_[np.nan, cl_step], cm_adjacent=np.r_[np.nan, cm_step],
                  raw_adjacent=np.r_[np.nan, raw_innovation], dut_adjacent=np.r_[np.nan, dut_step],
                  lag_adjusted=np.r_[np.nan, corrected], lag_adjusted_sum=integrated,
                  lag_adjusted_1s=np.r_[np.full(50, np.nan), one_sec])
    summary = dict(blocks=n, links=n-1, cl_reported=int(locked.sum()),
                   first_cnav_block=r['anchor'], crc_frames=r['frames'], cm_sign=orientation,
                   complete_code_periods=int(np.count_nonzero((expected == 0) & (np.arange(n)+75 <= n))),
                   phase_counts=np.bincount(expected, minlength=75).tolist(),
                   index_matches=int(np.sum(locked & (s['index'] == expected))),
                   peak_matches=int(np.sum(z['winner'] == expected)),
                   first_sample=int(r['start'][0]), tail_samples=int(IQ.stat().st_size//2-r['start'][-1]-N),
                   worst_ref_block=int(np.argmax(abs(cl_step)))+1, worst_dut_block=int(np.argmax(abs(dut_step)))+1,
                   weakest_margin_block=int(np.argmin(margin)), slope_hz_s=slope,
                   drift_cycles=dict(cm_integral=float(cl_step.sum()), dut_integral=float(dut_step.sum()),
                                     lag_adjusted=float(integrated[-1])), errors=errors)
    for name, v in dict(sample_error=mismatch, spacing_error=step_error, power_ratio=snr, margin=margin,
                        coherence=coherence, half_cycles=half, cl_cm_cycles=relative, cm_adjacent=cm_step,
                        cl_adjacent=cl_step, raw_adjacent=raw_innovation, dut_adjacent=dut_step,
                        lag_adjusted=corrected, lag_adjusted_1s=one_sec, doppler_error_hz=delta_hz,
                        doppler_step_hz=np.diff(s['hz'])).items():
        summary[name] = stats(v)
    return summary, fields


def check_mixer(r, codes, fields, summary):
    # Spot-check the fast slot mixer with per-sample complex128 quadrature at
    # both edges, a CNAV anchor and the worst carrier/code metrics for this PRN.
    blocks = sorted({0, len(r['t'])-1, r['anchor'], summary['worst_ref_block'],
                     summary['worst_dut_block'], summary['weakest_margin_block']})
    result = []
    offset = np.arange(10, 20) + 20*np.arange(CHIPS)[:, None]
    with IQ.open('rb') as f:
        for i in blocks:
            start = int(r['start'][i])
            f.seek(2*start)
            raw = np.fromfile(f, dtype='i1', count=N*2).astype('d').view('D')
            dt = (start+offset)/FS-r['t'][i]
            carrier = np.exp(-1j*TAU*(r['phase'][i]+r['hz'][i]*dt))
            exact = np.sum(raw[offset]*carrier*codes[1][r['expected'][i], :, None])
            fast = fields['cl_i'][i]+1j*fields['cl_q'][i]
            error = float(np.angle(fast*exact.conjugate())/TAU)
            result.append(dict(block=i, delta_cycles=error, relative_amplitude=float(abs(fast)/abs(exact)-1)))
            require(abs(error) < .001 and abs(result[-1]['relative_amplitude']) < .01, f'Slot mixer at block {i}')
    return result


def controls(s, r, z, codes, fields):
    """Mutate private arrays only. Exercise the same slot correlator and acceptance predicates."""
    i = len(s)//2
    result = dict(block=i, sample=int(r['start'][i]))
    try:
        align(np.delete(s, i), r)
    except ValueError as exc:
        require(f'block {i},' in str(exc), 'Gap incorrectly localized')
        result['deleted_symbol'] = str(exc)
    else:
        raise ValueError('Missed deleted symbol')
    for name, column, value, expected in (
            ('wrong_segment', 'index', (s['index'][i]+1) % 75, 'cl_index'),
            ('arc_restart', 'arc', 1, 'arc_change'),
            ('cm_inversion', 'soft', -s['soft'][i], 'cm_polarity'),
            ('frequency_pulse', 'hz', s['hz'][i]+50., 'dut_adjacent'),
            ('sample_jump', 'sample', s['sample'][i]+10, 'timing')):
        altered = s.copy()
        altered[column][i] = value
        report, detail = analyze(altered, r, z)
        errors = report['errors']
        block = i+1 if column == 'hz' else i
        require(expected in errors and block in errors[expected]['first_blocks'], f'Missed {name}')
        result[name] = dict(injected=float(value), detections=errors)
        if column == 'hz':
            result[name]['delta_cycles'] = float(detail['dut_adjacent'][i+1]-fields['dut_adjacent'][i+1])
    # A common carrier step affects both TDM components. Re-read and rotate a whole
    # interval before accumulation, keeping the independent CM predictor frozen.
    with IQ.open('rb') as f:
        f.seek(2*result['sample'])
        x = np.fromfile(f, dtype='i1', count=2*N).astype('f').view('F')
    for name, factor in [('quarter_turn', 1j), ('half_turn', -1), ('whole_turn', 1), ('blank_iq', 0)]:
        prefix = np.empty(N+1, 'F')
        prefix[0] = 0
        # These rotations are exact on the quantized complex samples.
        np.cumsum(x*factor, out=prefix[1:])
        probe = correlate(prefix, result['sample'], r, codes, slice(i, i+1))
        changed = {k: a.copy() for k, a in z.items()}
        for k in changed:
            changed[k][i] = probe[k][0]
        report, detail = analyze(s, r, changed)
        errors = report['errors']
        if not factor:
            require(errors['weak']['first_blocks'] == [i] and errors['incoherent']['first_blocks'] == [i],
                    'Missed blank IQ interval')
            result[name] = dict(power_ratio=float(detail['power_ratio'][i]), detections=errors)
            continue
        turn = {1j: .25, -1: .5, 1: 1.}[factor]
        delta = float(detail['cl_adjacent'][i]-fields['cl_adjacent'][i])
        observed = delta-round(delta-turn)
        require(abs(observed-turn) < 1e-5, f'Incorrect injected phase {name}')
        if turn == 1:
            require(not errors, 'A whole turn must be indistinguishable')
        else:
            for key in ('cl_adjacent', 'dut_adjacent'):
                require(errors[key]['first_blocks'] == [i, i+1], f'Missed {name} boundaries')
        result[name] = dict(turn=turn, observed_abs_principal_cycles=abs(delta-round(delta)), detections=errors)
    return result


def write_csv(path, fields):
    with path.open('x', newline='') as f:
        writer = csv.writer(f)
        writer.writerow(fields.keys())
        for row in zip(*fields.values(), strict=True):
            writer.writerow('' if isinstance(v, np.floating) and np.isnan(v) else v for v in row)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--symbols', type=Path, default=BASE / 'round4/final/symbols.csv')
    parser.add_argument('--cl-carrier', type=Path, help='CL phase CSV paired with --symbols')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    path, out = args.symbols.resolve(strict=True), args.out.resolve()
    carrier_path = args.cl_carrier.resolve(strict=True) if args.cl_carrier else None
    require(OUT.resolve() == OUT and OUT in out.parents, f'Use a new directory below {OUT}')
    out.mkdir(parents=True, exist_ok=False)
    start = time.monotonic()
    report = dict(passed=False, argv=sys.argv, python=sys.version, numpy=np.__version__, batch=BATCH,
                  inputs={}, satellites={}, controls={}, failures={}, limits=LIMIT, fs=FS, period=N,
                  loop_forward_lag_s=LAG, method=[
                      'Frozen S4 independent CM code times and CRC-valid CNAV anchors. CL index = (block-anchor) mod 75.',
                      'PocketSDR CM then CL, 10 samples per slot, all 75 CL segments per 20 ms. Block numbers start at 0.',
                      'Epoch center = (fractional_sample + (N-1)/2)/FS. Midpoint slot mixing. Phase units are cycles.',
                      'CM Doppler: symmetric 11-symbol mean (truncated ends), trapezoidal integral at actual centers.',
                      'DUT: updated frequency held to next center. Raw and ramp-lag-adjusted innovations both retained.',
                      'One fixed CM sign per satellite against S4 polarity transitions. CL remains signed.',
                      'Power ratio = squared prompt / sum of slot energies. Margin = expected power / strongest alternative.',
                      'Controls rotate or blank one raw IQ interval in memory with CM reference held fixed. No receiver rerun.',
                      'All statistics include acquisition. The first two CL indices may be absent. CSV index -1 denotes absent.',
                      'Innovation columns refer to the interval ending at the listed block. First block has no predecessor.'
                  ], limitations=[
                      'Modulo-one phase cannot expose an exact integer-cycle step. Lifted phase assumes the nearest branch.',
                      'No absolute ambiguity truth. Lock, a smooth pilot and integrated Doppler do not prove no slips.',
                      '20 ms prompts and 10 ms halves average short events. Partial leading and trailing symbols are outside coverage.',
                      'S4 and DUT observe the same IQ. CM alignment and Doppler do not independently certify the physical oscillator.',
                      'Filter lag is a steady-ramp approximation for the round-four gains. Integrated drift is not a slip count.',
                      'Thresholds are diagnostic gates for this static recording, not calibrated detection probabilities.'
                  ])
    try:
        inputs = [path, HERE]
        if carrier_path:
            inputs.append(carrier_path)
            report.update(cl_carrier=str(carrier_path), carrier_limits=CARRIER_LIMIT)
            report['method'].extend([
                'One verified arc per PRN, starting at block 2. Carrier rows match locked symbol samples in order.',
                'IQ phase is transported to center_sample with filtered CM Doppler before subtracting the first phase.',
                'Signed count and adjacent errors are exported minus IQ cycles without wrapping. Controls perturb CSV counts only.'
            ])
            report['limitations'].append('A +1 exported counter error is detectable relative to the chosen IQ lift. '
                                         'A physical whole-cycle rotation produces identical samples and remains unobservable.')
        for p in [*PIN, *inputs]:
            digest = report['inputs'][str(p)] = sha(p)
            require(p not in PIN or digest == PIN[p], f'Input digest mismatch {p}')
        manifest = {line.split()[1]: line.split()[0] for line in (REF / 'manifest.sha256').read_text().splitlines()}
        refs = {k: reference(k, manifest) for k in SV}
        exported = symbols(path)
        carrier = carriers(carrier_path) if carrier_path else None
        if carrier is not None:
            for k in SV:
                try:
                    align(exported[k], refs[k])
                    match_carrier(exported[k], carrier[k])
                except ValueError as exc:
                    raise ValueError(f'G{k:02}: {exc}') from exc
        codes = pocket_codes()
        prompts = measure(refs, codes)
        report['correlation_elapsed_s'] = time.monotonic()-start
        for k in SV:
            name = f'G{k:02}'
            try:
                s, r, z = exported[k], refs[k], prompts[k]
                summary, fields = analyze(s, r, z)
                report['satellites'][name] = summary
                if carrier is not None:
                    counts, columns = compare_carrier(s, carrier[k], r, fields)
                    summary['carrier'] = counts
                    fields.update(columns)
                    if counts['errors']:
                        summary['errors']['carrier'] = counts['errors']
                dest = out / (name+'.csv')
                write_csv(dest, fields)
                summary['csv_sha256'] = sha(dest)
                print(name, summary['blocks'], 'CL peaks', summary['peak_matches'], 'errors', summary['errors'], flush=True)
                require(not summary['errors'], f'{name} failed diagnostic gates')
                summary['per_sample_checks'] = check_mixer(r, codes[k], fields, summary)
                report['controls'][name] = controls(s, r, z, codes[k], fields)
                if carrier is not None:
                    report['controls'][name]['carrier'] = carrier_controls(s, carrier[k], r, fields)
            except Exception:
                report['failures'][name] = traceback.format_exc()
                print(report['failures'][name], file=sys.stderr)
        require(not report['failures'], f'Failed satellites: {list(report["failures"])}')
        report['totals'] = {key: sum(s[key] for s in report['satellites'].values())
                            for key in ('blocks', 'links', 'peak_matches', 'cl_reported', 'index_matches', 'crc_frames')}
        if carrier is not None:
            for key in ('rows', 'links'):
                report['totals']['carrier_'+key] = sum(v['carrier'][key] for v in report['satellites'].values())
        require(all(sha(p) == report['inputs'][str(p)] for p in inputs), 'Export or script changed during analysis')
        report['passed'] = True
    except Exception:
        report['error'] = traceback.format_exc()
        raise
    finally:
        report['elapsed_s'] = time.monotonic()-start
        report['peak_rss_mib'] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss/(2**20 if sys.platform == 'darwin' else 1024)
        with (out / 'summary.json').open('x') as f:
            json.dump(report, f, indent=2, allow_nan=False)
            f.write('\n')
        print(out / 'summary.json', flush=True)


if __name__ == '__main__':
    main()
