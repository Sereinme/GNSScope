"""Independent PocketSDR injections and full-search complex Gaussian nulls."""
import csv
import numpy as np
from s1_signals import Search, ROOT, NH


def controls(s, w):
    rng = np.random.default_rng(700+s.q)
    n = s.k*s.n
    for case, delay, freq in [('grid', 1230, -1500), ('edge', s.n-s.dec, 1000),
                              ('half', s.n-s.dec/2, 1000+s.step/2), ('noise', 0, 0)]:
        noise = case == 'noise'
        if noise:
            iq = rng.standard_normal((n,2), dtype='f').view('F').ravel()
            ids = np.arange(32)
        else:
            # One period at the original rate. Interpolate fractional delay linearly.
            ref = s.ref[6].repeat(3 if s.q else 10).astype(float)
            lo = int(delay)
            base = np.roll(ref, lo)*(1-delay+lo) + np.roll(ref, lo+1)*(delay-lo)
            t = np.arange(n)
            polarity = NH[((t-lo)//s.n+8)%20] if s.q else 1
            iq = (np.tile(base, s.k)*polarity*np.exp(2j*np.pi*freq*t/s.fs)).astype('F')
            ids = np.array([0,6,12])
        hits = s.scan(iq, ids)
        i = hits[:,0].argmax()
        ratio, lag, hz = hits[i,:3]
        err = (lag-delay+s.n/2)%s.n-s.n/2
        count = sum(hits[:,0] >= s.threshold)
        ok = count == 0 if noise else (ids[i] == 6 and ratio >= s.threshold and
             abs(err) <= s.dec/2 and abs(hz-freq) <= s.step/2)
        w.writerow([s.label, case, len(ids), '-' if noise else delay, '-' if noise else freq,
                    ids[i]+1, lag, hz, ratio, s.threshold, count, int(ok)])
        if not ok:
            raise AssertionError((s.label, case, hits[i]))


if __name__ == '__main__':
    ROOT.mkdir(parents=True, exist_ok=True)
    with (ROOT/'controls.csv').open('x') as f:
        writer = csv.writer(f)
        writer.writerow('signal case prns input_sample input_hz best_prn lag hz ratio threshold detections ok'.split())
        for q in [False, True]:
            controls(Search(q), writer)
            f.flush()
