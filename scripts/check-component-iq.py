"""Offline independent IQ controls and optional co-channel LabSat G28 evidence."""
import argparse
import csv
import io
import subprocess
from pathlib import Path

import numpy as np

import qa_common as qa
import s1_reference
from component_reference import generators
from qa_common import require


def run(binary, path, kind, prn, fs, offset, out, chunk=16381, duration=0, failure=False):
    args = [binary, path, kind, prn, fs, offset, duration, chunk, 1500, 40]
    proc = subprocess.run(list(map(str, args)), capture_output=True)
    if failure:
        require(proc.returncode != 0 and b'IQ' in proc.stderr, (kind, proc.stderr))
        return
    require(proc.returncode == 0, proc.stderr)
    out.write_bytes(proc.stdout)
    rows = list(csv.DictReader(io.StringIO(proc.stdout.decode('ascii'))))
    require(rows and all(int(r['prn']) == prn and int(r['sample_rate_hz']) == fs and
                         float(r['if_hz']) == offset and None not in r for r in rows), kind)
    decided = [int(r['decision_sample_exclusive']) for r in rows]
    require(all(b > a for a, b in zip(decided, decided[1:])) and decided[-1] <= path.stat().st_size // 2,
            'Decision outside recording or out of order')
    return rows


def column(rows, name):
    return np.asarray([float(r[name]) for r in rows])


def locked(rows):
    return [r for r in rows if r['state'] == 'Locked']


def lnav_words(bits):
    """IS-GPS-200N Table 20-XIV. Word 10 leaves D29* and D30* at zero."""
    masks = (0xbb1f3480, 0x5d8f9a40, 0xaec7cd00, 0x5763e680, 0x6bb1f340, 0x8b7a89c0)
    words, carry = [], 0
    for i in range(0, 300, 30):
        word = (carry << 30) | int(bits[i:i+30], 2)
        if carry & 1:
            word ^= 0x3fffffc0
        carry = word & 3
        for bit, mask in enumerate(masks):
            if bin(word & mask).count('1') % 2 != (word >> (5-bit)) & 1:
                return None
        words.append((word >> 6) & 0xffffff)
    return words if not carry else None


def ca_timing(path, env, peak):
    """Date the G28 recording from co-channel C/A alone, without aiding L1C."""
    fs, n = 10230000, 10230
    lag, fine = peak['delay_samples'], peak['doppler_hz']
    replica = env['gen_code_L1CA'](28).repeat(10)
    osc = (np.exp(-2j*np.pi*fine*np.arange(n)/fs)*replica).astype(np.complex64)
    z = np.empty(18000, dtype=complex)
    with path.open('rb') as f:
        for i in range(0, len(z), 10):
            f.seek(2*(lag+i*n+round(-i*n*fine/1575420000)))
            iq = np.fromfile(f, dtype=np.int8, count=20*n).astype(np.float32).view(np.complex64)
            z[i:i+10] = np.sum(iq.reshape(10, n)*osc, axis=1)
    z *= np.exp(-2j*np.pi*fine*np.arange(len(z))*.001)
    phase = np.unwrap(np.angle(np.convolve(z*z, np.ones(11), 'same')))/2
    prompt = (z*np.exp(-1j*phase)).real
    symbols = [prompt[i:i+17980].reshape(-1, 20).sum(axis=1) for i in range(20)]
    ix = int(np.argmax(np.sum(np.square(symbols), axis=1)))
    frames = []
    for polarity in (-1, 1):
        bits = ''.join(map(str, (symbols[ix]*polarity < 0).astype(int)))
        for i in range(len(bits)-299):
            if not bits.startswith('10001011', i):
                continue
            raw = bits[i:i+300]
            words = lnav_words(raw)
            if words:
                require(all(lnav_words(f'{int(raw, 2) ^ (1 << b):0300b}') is None for b in range(300)),
                        'Undetected LNAV word error')
                sf = (words[1] >> 2) & 7
                frames.append((20*i+ix, sf, (words[1] >> 7)*6, words[2] >> 14 if sf == 1 else None))
    require(frames == [(4508, 5, 115950, None), (10508, 1, 115956, 387)], ('G28 LNAV', frames))
    tick, _, tow, _ = frames[0]
    return dict(frames=frames, tx_sow_at_zero=tow-6-tick/1000-lag/fs, rejected_bit_flips=600)


def independent_l1(path, env):
    """Four circular 10 ms FFTs, then open-loop carrier removal over 18 s."""
    fs, n = 10230000, 102300
    x = np.fromfile(path, dtype=np.int8, count=8*n).astype(np.float32).view(np.complex64)
    t = np.arange(len(x))/fs
    peaks = {}
    for kind in ('L1CA', 'L1CD', 'L1CP'):
        m = n//10 if kind == 'L1CA' else n
        wave = env['gen_code_'+kind](28)
        code = wave[np.arange(m)*len(wave)//m]
        local = np.fft.fft(code).conj()
        def search(hz):
            z = (x*np.exp(-2j*np.pi*hz*t)).reshape(-1, m)
            row = np.sum(abs(np.fft.ifft(np.fft.fft(z, axis=1)*local, axis=1))**2, axis=0)
            return float(row.max()/row.mean()), hz, int(row.argmax())
        _, coarse, _ = max(map(search, range(-1500, 1501, 50)))
        ratio, fine, lag = max(map(search, range(coarse-25, coarse+26, 5)))
        require(ratio > 40 and lag == 89634 % m, (kind, ratio, lag))
        peaks[kind] = dict(delay_samples=lag, doppler_hz=fine, ratio=ratio)
    # No delay, frequency or secondary phase from the receiver is used here.
    lag = peaks['L1CP']['delay_samples']
    fine = peaks['L1CP']['doppler_hz']
    pilot = env['gen_code_L1CP'](28)[np.arange(n)*12//10]
    osc = (np.exp(-2j*np.pi*fine*np.arange(n)/fs)*pilot).astype(np.complex64)
    prompts = []
    with path.open('rb') as f:
        for i in range(1800):
            f.seek(2*(lag+i*n+round(-i*n*fine/1575420000)))
            iq = np.fromfile(f, dtype=np.int8, count=2*n).astype(np.float32).view(np.complex64)
            prompts.append(np.dot(iq, osc)*np.exp(-2j*np.pi*fine*0.01*i))
    z = np.array(prompts)
    phase = np.unwrap(np.angle(z**2))/2
    signs = np.sign((z*np.exp(-1j*phase)).real)
    overlay = env['sec_code_L1CP'](28)
    scores = abs(np.correlate(np.tile(overlay, 2)[:-1], signs, mode='valid'))
    ix = int(scores.argmax())
    require(scores[ix] == 1800 and np.partition(scores, -2)[-2] < 150, 'Ambiguous G28 overlay')
    hz = fine + np.polyfit(np.arange(len(z))*.01, phase, 1)[0]/(2*np.pi)
    ca = ca_timing(path, env, peaks['L1CA'])
    require(round((ca['tx_sow_at_zero']+lag/fs)*100) % 1800 == ix, 'G28 C/A and L1CO clocks disagree')
    return dict(peaks=peaks, ca=ca, overlay_phase=ix, matched_chips=1800, mean_hz=float(hz))


def sky(binary, out, env, path):
    qa.replay_metadata(path)
    require(qa.digest(path) == qa.LABSAT_L1_SHA256, 'Expected original LabSat L1 recording')
    ref = independent_l1(path, env)
    fs = 10230000
    results = dict(independent=ref, input_sha256=qa.LABSAT_L1_SHA256, ini_sha256=qa.LABSAT_L1_INI_SHA256)
    series = []
    for kind in ('L1CD', 'L1CP'):
        rows = run(binary, path, kind, 28, fs, 0, out/f'{kind}.csv')
        require(rows[0]['state'] == 'Candidate' and float(rows[0]['sample']) == ref['peaks'][kind]['delay_samples']
                and abs(float(rows[0]['doppler_hz'])-ref['peaks'][kind]['doppler_hz']) <= 25, kind)
        data = locked(rows)
        require(len(data) == 10959 and len(rows) == len(data)+4 and
                all(r['segment'] == '0' and r['peak_shift_samples'] == '0' for r in data), kind)
        samples = column(data, 'sample')
        hz = column(data, 'doppler_hz')
        require(abs(np.diff(samples)-102300).max() < 1 and abs(np.mean(hz[:1794])-ref['mean_hz']) < 1,
                'G28 timing or frequency drift')
        series.append((samples, hz))
        signs = np.sign(column(data, 'soft'))
        results[kind] = dict(locked=len(data), first_sample=float(samples[0]),
                             last_decision_exclusive=int(data[-1]['decision_sample_exclusive']),
                             min_hz=float(hz.min()), max_hz=float(hz.max()), losses=0)
        if kind == 'L1CP':
            overlay = env['sec_code_L1CP'](28)
            index = (ref['overlay_phase']+6+np.arange(len(data))) % 1800
            polarity = signs*overlay[index]
            require(np.all(polarity == polarity[0]) and all(not r['secondary_index'] for r in data[:127]),
                    'G28 L1CO disagreement or premature synchronization')
            np.testing.assert_array_equal(column(data[127:], 'secondary_index'), index[127:])
            np.testing.assert_array_equal(column(data[127:], 'pilot_polarity'), polarity[127:])
            results[kind].update(matched_chips=len(data), synchronized=len(data)-127)
        else:
            require(np.all(signs == signs[0]) and all(not r['secondary_index'] for r in data),
                    'Expected constant data polarity, no overlay')
            results[kind].update(sign_transitions=0, navigation_evidence=False)
        wrong = run(binary, path, kind, 27, fs, 0, out/f'{kind}-wrong.csv', duration=100)
        require(not locked(wrong), 'Wrong PRN locked')
    ds, df = [float(abs(a-b).max()) for a, b in zip(*series)]
    require(ds < .25 and df < 3, (ds, df))
    results.update(max_component_offset_samples=ds, max_doppler_difference_hz=df)
    return results


def synth(env, path, kind, prn, fs, offset, hz, delay, periods, fault=None):
    """No receiver replicas. Evaluate reference waveforms at the transmitted code rate."""
    rng = np.random.default_rng(8700+prn)
    bds = kind == 'B1I'
    rf = 1561098000 if bds else 1575420000
    n = fs // (1000 if bds else 100)
    code = env['gen_code_' + kind](prn)
    ca = env['gen_code_L1CA'](prn) if not bds else None
    sec = env['sec_code_' + kind](prn) if kind != 'L1CD' else np.ones(1)
    signs = rng.choice([-1, 1], size=periods+18)
    span = (20 if len(sec) == 20 else 2) if bds else 1
    with path.open('xb') as f:
        for i in range(periods):
            k = i*n + np.arange(n)
            # Step at a code boundary, or cut through a symbol to test the
            # distinction between an erasure and a corrected BOC maximum.
            slip = 0
            if fault in ('side', 'early'):
                slip = (6 if fault == 'side' else -6) * (k >= 11*n+delay)
            elif fault == 'split' and i >= 11:
                slip = 6
            t = (k-delay-slip) * (1+hz/rf) / n
            symbol = np.floor(t).astype(np.int64)
            sign = sec[(symbol+17) % len(sec)]
            if kind != 'L1CP':
                sign = sign * signs[(symbol+17)//span]
            carrier = np.exp(1j*(0.71+2*np.pi*(offset+hz)*k/fs))
            x = 4. * code[np.floor(t*len(code)).astype(np.int64) % len(code)] * sign * carrier
            if fault == 'ca':
                x = np.zeros(n, dtype=complex)
            if ca is not None:
                x += 6. * ca[(k//12) % len(ca)] * np.exp(2j*np.pi*(offset+hz)*k/fs)
            y = x + 16*(rng.normal(size=n)+1j*rng.normal(size=n))
            if fault == 'loss' and 10 <= i < 16:
                y.fill(0.)
            np.clip(np.rint(y.view(np.float64)), -128, 127).astype(np.int8).tofile(f)


def synthetic(binary, out, env):
    checks = {}
    for kind, prn, hz in [('B1I', 6, -1037), ('B1I', 59, 874), ('L1CD', 28, 412), ('L1CP', 28, -427)]:
        label = f'{kind}-{prn}'
        fs = 8184000 if kind == 'B1I' else 12276000
        n = fs // (1000 if kind == 'B1I' else 100)
        offset = -181375 if hz < 0 else 233215
        delay = n // 3 + 11
        path = out / (label + '.iq')
        periods = 158 if prn == 6 else 36
        synth(env, path, kind, prn, fs, offset, hz, delay, periods)
        def replay(source, name, **kwargs):
            return run(binary, source, kind, prn, fs, offset, out / f'{label}-{name}.csv', **kwargs)
        rows = replay(path, 'base')
        require(rows == replay(path, 'chunk', chunk=262147), 'Chunk-dependent output for '+label)
        actual = locked(rows)
        require(rows[0]['state'] == 'Candidate' and abs(float(rows[0]['sample'])-delay) <= 1
                and len(actual) == periods-7 and len({r['segment'] for r in actual}) == 1, label)
        rf = 1561098000 if kind == 'B1I' else 1575420000
        samples = column(actual, 'sample')
        error = samples - delay - n*np.arange(6, periods-1)/(1+hz/rf)
        df = abs(column(actual, 'doppler_hz')-hz)
        require(abs(error).max() < 1.25 and np.median(df)< (12 if kind == 'B1I' else 1.5),
                (label, abs(error).max(), np.median(df)))
        if prn == 6:
            require(all(int(r['secondary_index']) == (i+6+17) % 20 for i, r in enumerate(actual) if i>=119), label)
        if prn == 59:
            require(all(not r['secondary_index'] for r in actual), 'D2 must not infer NH20')
        wrong = run(binary,path,kind,prn-1 if prn != 6 else 7,fs,offset,out/f'{label}-wrong.csv', duration=45)
        require(not locked(wrong), 'Wrong code locked on '+label)
        gap = out / (label + '-gap.iq')
        synth(env, gap, kind, prn, fs, offset, hz, delay, 79, 'loss')
        discontinuous = replay(gap, 'loss')
        require([r['state'] for r in discontinuous].count('Lost') == 1 and
                {r['segment'] for r in locked(discontinuous)} == {'0','1'} and
                all(not (11*n <= float(r['sample']) < 16*n) for r in locked(discontinuous)),
                'Interruption not isolated for '+label)
        dropped = out / (label + '-dropped.iq')
        raw = path.read_bytes()
        dropped.write_bytes(raw[:2*11*n] + raw[2*(11*n+487):])
        jump = replay(dropped, 'dropped')
        require([r['state'] for r in jump].count('Lost') == 1 and
                {r['segment'] for r in locked(jump)} == {'0', '1'} and
                abs(float(jump[-1]['sample'])+487-samples[-1])<.1, 'Missing IQ pairs not isolated for '+label)
        checks[label] = dict(locked=len(actual), max_delay_error_samples=float(abs(error).max()),
                             median_doppler_error_hz=float(np.median(df)), input_sha256=qa.digest(path),
                             sample_rate_hz=fs, if_hz=offset, delay_samples=delay, doppler_hz=hz,
                             chunk_invariant=True, wrong_prn_locks=0, reacquired=True, dropped_pairs=487)
        if kind != 'B1I':
            for fault in ('side', 'early', 'split', 'ca'):
                other = out / f'{label}-{fault}.iq'
                synth(env,other,kind,prn,fs,offset,hz,delay,24,fault)
                trial = replay(other, fault)
                measured = locked(trial)
                if fault == 'ca':
                    require(not measured,'A C/A-only recording locked as '+kind)
                else:
                    shifts = [int(r['peak_shift_samples']) for r in measured if int(r['peak_shift_samples'])]
                    step = -6 if fault == 'early' else 6
                    weak = [r for r in trial if r['state'] == 'Weak']
                    require(len(weak) == int(fault == 'split') and shifts == [step] and
                            len(measured) + len(weak) == 17 and
                            abs(float(measured[-1]['sample'])-delay-step-22*n/(1+hz/rf))<1.25,
                            (label, fault, shifts, len(measured), len(weak)))
            checks[label].update(half_chip_recovered=True, ca_only_locks=0)
    for name, raw in [('empty', b''), ('truncated', b'\xff'*171)]:
        path = out/(name+'.iq')
        path.write_bytes(raw)
        run(binary,path,'B1I',6,8184000,0,None,failure=True)
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--sky', type=Path, help='Run the independent LabSat L1 check only')
    args = parser.parse_args()
    out = qa.fresh_directory(args.out)
    digest = qa.digest(args.binary)
    env = generators()
    checks = sky(args.binary, out, env, args.sky) if args.sky else synthetic(args.binary, out, env)
    require(qa.digest(args.binary)==digest, 'Binary changed during replay')
    qa.save(out/'summary.json',dict(passed=True, reference=s1_reference.COMMIT,
                                   reference_sha256=s1_reference.SHA256,binary_sha256=digest,checks=checks))
    print(checks)


if __name__ == '__main__':
    main()
