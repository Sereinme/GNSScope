"""PRN 28 only. Check Q5 timing against I5 CNAV, IS-GPS-705J §§3.3, 20."""
import csv
import numpy as np
from s1_signals import ROOT, NH, Search, reference, sequence
from s1_cnav import check


def symbols(s, blocks):
    xa = np.resize(sequence(8190, [0,1,3,4]), 10230)
    xb = sequence(8191, [0,1,5,6,7,9,10,12])
    code = 1-2*(xa ^ np.resize(np.roll(xb, -6477), 10230))
    nh = np.array([1-2*int(b) for b in '0000110101'])
    ref, overlay = reference(True, i5=True)
    np.testing.assert_array_equal(code, ref)
    np.testing.assert_array_equal(nh, overlay)
    code = code.repeat(3).astype('f')
    phase = int(blocks[0]['nh_index'])
    assert all(int(b['nh_index']) == phase for b in blocks)
    values, samples = [], []
    last = None
    for b in blocks:
        start = int(b['sample'])
        hz = int(b['mixer_hz'])
        if hz != last:
            mixer = np.exp(-2j*np.pi*hz*np.arange(s.n)/s.fs).astype('F')
            last = hz
        iq = s.read(start, 20*s.n).reshape(20,-1)*mixer
        pilot = np.einsum('ij,j->i', iq, s.codes[27])*np.roll(NH, -phase)
        data = np.einsum('ij,j->i', iq, code)
        # Each primary epoch shares carrier phase, with components in quadrature.
        values.extend((data*pilot.conj()).imag)
        samples.extend(start+s.n*np.arange(20))
    first = (-phase)%10
    end = first+(len(values)-first)//10*10
    signs = (np.array(values[first:end]).reshape(-1,10)@nh)<0
    return [dict(sample=t, polarity_change=int(change)) for t,change in
            zip(samples[first:end:10], np.diff(signs, prepend=signs[0]))]


if __name__ == '__main__':
    with (ROOT/'Q5_28.csv').open() as f:
        frames = list(check(symbols(Search(True), list(csv.DictReader(f)))))
    with (ROOT/'I5_cnav.csv').open('x') as f:
        w = csv.writer(f)
        w.writerow('symbol sample skip invert path_cost prn type next_tow_s alert crc_remainder bits'.split())
        w.writerows(frames)
    assert len(frames) >= 2 and all(r[5] == 28 for r in frames)
    assert all(b[0]-a[0] == 600 and (b[7]-a[7])%604800 == 6 for a,b in zip(frames, frames[1:]))
