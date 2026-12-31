#!/usr/bin/env python3
"""Check Blood's level, spectrum and sample clock diagnostics against NumPy."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

import numpy as np

from blood_qa import ROOT, require


def measurements(e, block, full, complex_input):
    stats = e['iq']
    require(stats['samples'] == len(block), 'measurement window')
    v = block / full
    def close(field, value):
        require(abs(stats[field] - value) < 1e-10, (field, stats[field], value))

    for k, x in [('i', v.real), ('q', v.imag)]:
        close('mean_' + k, np.mean(x))
        close('rms_' + k, np.sqrt(np.mean(x*x)))
        hist = np.bincount(np.clip(np.floor((x+1)*12).astype(int), 0, 23), minlength=24)
        expected = ((hist*1000+len(v)//2)//len(v)).tolist() if complex_input or k == 'i' else []
        require(stats['hist_' + k] == expected, 'histogram ' + k)
    values = np.r_[v.real, v.imag] if complex_input else v.real
    close('peak', np.abs(values).max())
    close('clipped', np.mean(np.abs(values) >= .99))
    corr = np.corrcoef(v.real, v.imag)[0, 1] if np.var(v.real) > 1e-18 and np.var(v.imag) > 1e-18 else 0
    close('correlation', corr)
    rms = 10*np.log10(max(1e-12, np.mean(np.abs(v)**2)))
    require(abs(e['rms_dbfs'] - rms) < 1e-10, 'RMS calibration')
    if len(v) < 256:
        require(not e['spectrum'], 'FFT over incomplete window')
        return 0.
    w = np.hanning(256)
    frames = v[:len(v)//256*256].reshape(-1, 256)
    power = np.mean(np.abs(np.fft.fft(frames*w, axis=1))**2, axis=0)/w.sum()**2
    expected = 10*np.log10(np.maximum(1e-12, np.fft.fftshift(power)))
    error = float(np.max(np.abs(np.asarray(e['spectrum'])-expected)))
    require(error < 1e-8, f'FFT error {error} dB')
    return error


def exercise(binary, root):
    maximum = 0.
    for layout in ('iq8', 'iq16', 'real8', 'real16', 'ls4'):
        complex_input = not layout.startswith('real')
        dtype = '<i2' if layout.endswith('16') else 'i1'
        full = 32768 if layout.endswith('16') else 128
        # Odd samples per millisecond force reads across LS4 word boundaries.
        ms = 4001
        count = 81*ms+3
        raw = np.random.default_rng(8357).integers(-full, full, size=(count, 2 if complex_input else 1), dtype=dtype)
        v = raw[:, 0].astype(float) + (1j*raw[:, 1] if complex_input else 0j)
        source = root / ('校准.LS4' if layout == 'ls4' else f'level-{layout}.dat')
        if layout == 'ls4':
            source.write_bytes(raw.reshape(-1, 8)[:, ::-1].tobytes())
            source.with_suffix('.ini').write_text('#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\n'
                'SFT=16\nSMP_OFFSET=0\nBW_DIV_A=1\nSMP=4001000\n[channel A]\nCFA=1575420000\nBUF_SIZE_A=1\n')
        else:
            source.write_bytes(raw.tobytes())
        args = [binary, '--jsonl', 'L1CA', source, '--layout', layout, '--rate', str(ms*1000), '--prns', '1,2',
                '--interval-ms', '27', '--if', '1150000' if not complex_input else '0', '--width', '500']
        def run(*options):
            return subprocess.check_output([*args, *options], env=dict(os.environ, BLOOD_THREADS='4'), timeout=30)
        output = run('--chunk-ms', '1')
        require(run('--serial', '--chunk-ms', '57') == output, f'{layout} read size or parallelism')
        records = [json.loads(line) for line in output.splitlines()]
        require([e['sample'] for e in records] == [27*ms, 54*ms, 81*ms, count], 'publication clock')
        require(records[-1]['pvt_due'] is False and not records[-1]['ranges'], 'tail is diagnostic only')
        require(all(not r['nav_global']['ionosphere'] and r['nav_global']['ephemerides'] == 0 for r in records), 'spurious model')
        for e in records:
            end = e['sample']
            maximum = max(maximum, measurements(e, v[end-(3 if end == count else ms):end], full, complex_input))
        if layout == 'iq8':
            unpacked = output
        if layout == 'ls4':
            require(output == unpacked, 'packed pair differs')
        for line, e in zip(run('--no-grid').splitlines(), records):
            reduced = json.loads(line)
            require(not reduced['spectrum'] and reduced['iq'] == e['iq'] and reduced['rms_dbfs'] == e['rms_dbfs'], 'disabled spectrum')
    print(json.dumps(dict(layouts=5, publications=20, max_spectrum_error_db=maximum)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/gnsscope-blood')
    args = parser.parse_args()
    qa = ROOT / 'target/qa'
    qa.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=qa, prefix='blood-signal-') as tmp:
        exercise(args.binary, Path(tmp))
