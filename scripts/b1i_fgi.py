"""Independent D1 checks for the 2014-01-31 Finnish B1I recording."""
import hashlib
import math

import numpy as np

from component_reference import generators
from qa_common import require

FS = 6_500_000
# RTKLIB 71db0ffa, BDT 421, Toe 464400, eph2pos clock minus TGD1.
# MGEX brdm0310.14p lacks C11 at this Toe. For that PRN only, pass the
# two independently demodulated 114-byte messages below to decode_bds_d1.
REFERENCE = {
    'C07': [(-7980472.106200707, 26773862.016129918, 31654977.226807024, .0004453554461834517)],
    'C09': [(-9331383.60428609, 39317104.65376421, 11692317.648759753, .0002268336807695469),
            (-9304114.877302222, 39344522.09866763, 11621292.78093926, .0002268343508098219)],
    'C10': [(6555170.829025027, 34909461.859532416, 22879445.65988381, -9.141889246739965e-05),
            (6562468.207883593, 34871212.192304574, 22935445.501626544, -9.141802157779268e-05)],
    'C11': [(27556456.14589924, 3102933.177100775, -2435657.0518354876, -.00086938264359032961),
            (27547685.057654887, 3106009.3956213747, -2528737.927593573, -.00086938360661555818)],
    'C14': [(18405053.713619314, -1605696.8163729773, 20950129.803080272, .0008827661562725625),
            (18368187.77574579, -1544130.303786429, 20986902.636880085, .0008827652538519381)],
}


def navigation(sat, frames):
    # Index D1 subframes from the first observed SF5. Loss interrupts C07
    # and C13. Never assemble an orbit from pages in two different arcs.
    indices = {'C07': [1, 2, 3, 4, 5, 8, 9], 'C13': [0, 1, 4, 5, 6, 7]}.get(sat, range(10))
    new_segment = {'C07': 8, 'C13': 4}.get(sat, 10)
    expected = [(466134000 + 6000*i, (i-1) % 5 + 1, int(i >= new_segment)) for i in indices]
    require([(int(f['bdt_start_ms']), int(f['id']), int(f['segment'])) for f in frames] == expected, sat)
    assembled = [f for f in frames if f['orbit']]
    refs = REFERENCE.get(sat, [])
    require(len(assembled) == len(refs), (sat, 'ephemeris count'))
    orbit = 'Meo' if sat in ('C11', 'C13', 'C14') else 'Igso'
    aode, aodc = {'C11': (15, 0), 'C14': (21, 12)}.get(sat, (1, 0))
    differences = []
    for i, (frame, ref) in enumerate(zip(assembled, refs)):
        sow = 466140 + 30*i
        require(frame['id'] == '3' and frame['orbit'] == orbit and frame['sat_h1'] == 'false' and
                frame['ura_index'] == '0' and frame['bdt_week'] == '421' and frame['toe_s'] == '464400' and
                int(frame['sent_sow']) == sow and (int(frame['aode']), int(frame['aodc'])) == (aode, aodc), sat)
        de = math.dist(ref[:3], [float(frame[k]) for k in ('x_m', 'y_m', 'z_m')])
        dc = abs(ref[3] - float(frame['clock_s']))
        require(de < .001 and dc < 1e-14, (sat, sow, de, dc))
        differences.append(dict(sent_sow=sow, ecef_difference_m=de, clock_difference_s=dc))
    source = 'C11 open loop' if sat == 'C11' else 'MGEX brdm0310.14p'
    return dict(frames=len(frames), orbit=orbit if assembled else None, comparisons=differences,
                orbit_reference=source if assembled else None)


def d1_message(bits):
    """Pack three subframes in RTKLIB order. These two messages need no BCH repairs."""
    def check(word):
        syndrome = 0
        for bit in word:
            syndrome = (int(bit) << 3) ^ ((syndrome & 1)*12) ^ (syndrome >> 1)
        require(syndrome == 0, 'Nonzero C11 BCH syndrome')

    data = bytearray()
    for i in range(0, 901, 300):
        require(bits[i:i+11].tolist() == [1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0], 'C11 preamble or polarity')
    for frame in bits[:900].reshape(3, 300):
        check(frame[15:30])
        row = list(frame[:30])
        for word in frame[30:].reshape(9, 30):
            a, b = word[::2], word[1::2]
            check(a)
            check(b)
            row.extend([*a[:11], *b[:11], *a[11:], *b[11:]])
        data.extend(np.packbits(row).tobytes())
    return data


def c11_reference(iq, frames):
    """Open-loop correlation with fixed frequency guesses, independent of Rust tracking."""
    env = generators()
    code = env['gen_code_B1I'](11)
    overlay = env['sec_code_B1I'](11)
    samples = np.memmap(iq, np.int8, mode='r').reshape(-1, 2)
    ms = FS//1000
    replica = np.fft.fft(code[np.arange(ms)*2046//ms]).conj()
    reference = []
    for start_ms, sow, hz, digest in [
        (6400, 466140, -1628, '2df4aa1841499781dde75077c961b7d4a5869e49839559017a7c567b72f89c08'),
        (36400, 466170, -1629, '4d68a3dd6bd4e6247e0ab5469bb3fc3ee675012e26f7cefc3743462368918c21'),
    ]:
        start = start_ms*ms
        period = ms/(1 + hz/1_561_098_000.)
        omega = -2j*np.pi*hz/FS
        block = samples[start:start+40*ms]
        wiped = (block[:, 0]+1j*block[:, 1])*np.exp(omega*np.arange(len(block)))
        corr = np.fft.ifft(np.fft.fft(wiped.reshape(40, ms))*replica)
        phase = np.argmax((abs(corr)**2).sum(axis=0))
        offset = np.argmax([abs(np.dot(corr[:20, phase], np.roll(overlay, k))) for k in range(20)])
        origin = float(start + phase + offset*period)
        index = np.arange(20*ms)
        mixer = np.exp(omega*index)
        symbols = np.empty(911, dtype=complex)
        for j in range(len(symbols)):
            edge = origin + j*20*period
            pos = round(edge)
            x = samples[pos:pos+len(index)]
            chips = np.floor((index + (pos-edge))*(2046/period)).astype(int)
            signs = code[chips % 2046]*overlay[(chips//2046) % 20]
            symbols[j] = ((x[:, 0]+1j*x[:, 1])*mixer*signs).sum()*np.exp(omega*pos)
        # The first preamble bit is one. Recover sign changes across symbols.
        flips = (symbols[1:]*symbols[:-1].conj()).real < 0
        bits = np.r_[1, 1 ^ np.bitwise_xor.accumulate(flips.astype(np.uint8))]
        message = d1_message(bits)
        require(hashlib.sha256(message).hexdigest() == digest, ('C11 D1 bits', start_ms))
        (iq.parent/f'C11-{start_ms}.bin').write_bytes(message)
        frame, = [f for f in frames if f['id'] == '1' and int(f['bdt_start_ms']) == sow*1000]
        require(abs(float(frame['start_sample'])-origin) < 1, 'C11 frame boundary')
        reference.append(dict(sent_sow=sow, start_sample=origin, doppler_hz=hz, d1_sha256=digest))
    return reference
