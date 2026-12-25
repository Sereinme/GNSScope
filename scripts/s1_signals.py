"""Standalone S1 PCPS. Run at repository root with Python, NumPy and SciPy."""
import ast
import csv
import os
from pathlib import Path
from types import SimpleNamespace

import numpy as np
from scipy.fft import fft, ifft
from s1_reference import read_reference

if not __debug__:
    raise SystemExit('Signal reference QA requires assertions. Disable -O and PYTHONOPTIMIZE.')

BASE = Path('target/rc070/signals')
ROOT = BASE/os.environ.get('S1_RUN', '.')
if not any(ROOT.resolve().is_relative_to(base.resolve()) for base in (BASE, Path('target/qa'))):
    raise ValueError('S1_RUN must be within target/qa or target/rc070/signals')
# IS-GPS-200N Table 3-IIa and IS-GPS-705J Table 3-Ia, SV codes 1..32.
CM = [int(x, 8) for x in '''742417664 756014035 002747144 066265724 601403471
703232733 124510070 617316361 047541621 733031046 713512145 024437606
021264003 230655351 001314400 222021506 540264026 205521705 064022144
120161274 044023533 724744327 045743577 741201660 700274134 010247261
713433445 737324162 311627434 710452007 722462133 050172213'''.split()]
Q5 = [1701,323,5292,2020,5429,7136,1041,5947,4315,148,535,1939,5206,5910,
      3595,5135,6082,6990,3546,1523,4548,4484,1893,3961,7106,5299,4660,276,
      4389,3783,1591,1601]
NH = np.array([1-2*int(b) for b in '00000100110101001110'])


def sequence(length, taps):
    chips = [1]*13
    for i in range(length-13):
        chips.append(sum(chips[i+j] for j in taps) % 2)
    return np.array(chips)


def replicas(q):
    if q:
        xa = np.resize(sequence(8190, [0,1,3,4]), 10230)
        xb = sequence(8191, [0,1,5,6,7,9,10,12])
        return np.array([1-2*(xa ^ np.resize(np.roll(xb, -k), 10230)) for k in Q5])
    codes = np.zeros((32, 20460), int)
    states = np.array(CM)
    for j in range(0, 20460, 2):
        codes[:, j] = 1-2*(states & 1)
        states = (states >> 1) ^ ((states & 1)*0o445112474)
    return codes


def reference(q, i5=False):
    # Run only the pinned PocketSDR code generators, supplying parity locally.
    src = read_reference()
    env = dict(np=np, L2CM={}, L5Q={}, L5I={}, L5_XA=[], L5_XB=[],
               sdr_func=SimpleNamespace(xor_bits=lambda n: bin(n).count('1') % 2))
    tree = ast.parse(src)
    names = 'gen_code_L2CM gen_code_L2C mod_code gen_code_L5Q gen_code_L5I gen_code_L5_XA gen_code_L5_XB LFSR'.split()
    for node in tree.body:
        if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
            key = node.targets[0].id
            if key in ('CHIP','NH20','NH10','L2CM_R_init_1','L5Q_XB_adv','L5I_XB_adv'):
                env[key] = ast.literal_eval(node.value)
        if isinstance(node, ast.FunctionDef) and node.name in names:
            exec(compile(ast.Module([node], []), 'pocket.py', 'exec'), env)
    np.testing.assert_array_equal(NH, env['NH20'])
    if i5:
        return env['gen_code_L5I'](28), env['NH10']
    gen = env['gen_code_L5Q' if q else 'gen_code_L2CM']
    ref = np.array([gen(i) for i in range(1,33)])
    np.testing.assert_array_equal(replicas(q), ref)
    return ref


class Search:
    def __init__(self, q):
        self.q = q
        self.label = 'Q5' if q else 'CM'
        self.file = Path(os.environ.get('GNSSCOPE_QA_FIXTURES', '.'))/'data/labsat4'/('File_L5.dat' if q else 'File_L2C.dat')
        self.fs = 30690000 if q else 10230000
        self.n = 30690 if q else 204600
        self.dec = 1 if q else 5
        self.k = 12 if q else 2
        self.step = self.fs/self.n/2
        self.threshold = 4.5 if q else 15
        self.ref = reference(q)
        self.codes = replicas(q).repeat(3 if q else 10, axis=1).astype('f')
        self.spec = fft(self.codes[:, ::self.dec]).conj()

    def read(self, sample, count):
        buf = np.fromfile(self.file, 'i1', count=2*count, offset=2*sample)
        if len(buf) != count*2:
            raise EOFError(sample)
        return buf.astype('f').view('F')

    def scan(self, iq, ids):
        # Two fractional shifts; integer bins are circular shifts in frequency.
        x = iq.reshape(self.k, -1, self.dec).mean(axis=2)
        n = x.shape[1]
        spec = self.spec[ids]
        best = np.zeros((len(ids), 5))
        for half in range(2):
            base = fft(x*np.exp(-1j*np.pi*half*np.arange(n)/n).astype('F'))
            extent = int(5000/self.step)
            for b in range(-extent+half, extent+1, 2):
                shifted = np.roll(base, -(b//2), axis=1)
                power = sum(abs(ifft(spec*row, workers=4))**2 for row in shifted)
                delays = power.argmax(axis=1)
                peaks = power.max(axis=1)
                noise = power.mean(axis=1)
                scores = peaks/noise
                better = scores > best[:,0]
                best[better] = np.column_stack((scores, delays*self.dec, np.full(len(ids), b*self.step),
                                                peaks, noise))[better]
        return best


if __name__ == '__main__':
    ROOT.mkdir(parents=True, exist_ok=True)
    for q in (False, True):
        s = Search(q)
        with (ROOT/f'{s.label}_pcps.csv').open('x') as out:
            w = csv.writer(out)
            w.writerow('start_s stop_s prn ratio delay_samples hz peak mean pass'.split())
            for t in [0, 25, 55 if q else 100]:
                count = s.n*s.k
                hits = s.scan(s.read(t*s.fs, count), np.arange(32))
                for i in hits[:,0].argsort()[::-1]:
                    ok = hits[i,0] >= s.threshold
                    w.writerow([t, t+count/s.fs, i+1, *hits[i], int(ok)])
                    if ok:
                        print(s.label, t, i+1, hits[i,:3], flush=True)
                out.flush()
