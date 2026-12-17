"""Check CM symbol timing with CNAV headers and CRC-24Q, IS-GPS-200N Fig 3-14, §30."""
import csv
import numpy as np
from s1_signals import ROOT


def decode(symbols):
    # Hard-decision Viterbi, unknown initial and terminal states, newest bit at MSB.
    reg = np.arange(128).reshape(64, 2)
    expected = np.array([[(i & g).bit_count()%2 for g in (0o171,0o133)]
                         for i in range(128)]).reshape(64,2,2)
    cost = np.zeros(64, int)
    path = []
    for pair in symbols[:len(symbols)//2*2].reshape(-1,2):
        candidates = cost[reg%64]+(expected != pair).sum(axis=2)
        path.append(candidates.argmin(axis=1))
        cost = candidates.min(axis=1)
    state = cost.argmin()
    bits = []
    for decisions in reversed(path):
        bits.append(str(state>>5))
        state = (state*2+decisions[state])%64
    return ''.join(reversed(bits)), cost.min()


def crc(frame):
    rem = 0
    for b in frame:
        rem = (rem<<1) | int(b)
        if rem & (1<<24):
            rem ^= 0x1864cfb
    return rem


def check(rows):
    signs = np.cumsum([int(r['polarity_change'] or 0) for r in rows])%2
    for skip in range(2):
        for invert in range(2):
            bits, errors = decode(signs[skip:] ^ invert)
            for i in range(len(bits)-299):
                msg = bits[i:i+300]
                if msg.startswith('10001011') and crc(msg) == 0:
                    j = skip+2*i
                    yield [j, rows[j]['sample'], skip, invert, errors, int(msg[8:14],2),
                           int(msg[14:20],2), int(msg[20:37],2)*6, msg[37], crc(msg), msg]


if __name__ == '__main__':
    with (ROOT/'CM_28.csv').open() as f:
        frames = list(check(list(csv.DictReader(f))))
    with (ROOT/'CM_cnav.csv').open('x') as f:
        w = csv.writer(f)
        w.writerow('block sample skip invert path_cost prn type next_tow_s alert crc_remainder bits'.split())
        w.writerows(frames)
    assert len(frames) >= 2 and all(r[5] == 28 for r in frames)
    assert all(b[0]-a[0] == 600 and (b[7]-a[7])%604800 == 12 for a,b in zip(frames, frames[1:]))
