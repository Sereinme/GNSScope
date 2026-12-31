"""Short IQ fixtures for the Blood workbench checks. Only the Python standard library is needed."""

import hashlib
import io
import json
import re
import struct

from blood_qa import Case, ROOT, require


# IS-GPS-705, Table 3-Ia. The L5 interference test uses the same two SVs.
ADVANCE = {3: (804, 5292), 28: (5918, 276)}
NH10 = (1, 1, 1, 1, -1, -1, 1, -1, 1, -1)
NH20 = (1, 1, 1, 1, 1, -1, 1, 1, -1, -1, 1, -1, 1, -1, 1, 1, -1, -1, -1, 1)


def ca_recording(root):
    # Use the existing independent code table without running its generator.
    table = (ROOT / 'crates/gnss-data/src/prn_codes.inl').read_text()
    code = re.findall(r'-?1\b', table.split('// PRN 4\n')[1].split('],')[0])
    require(len(code) == 1023, 'reference C/A table')
    iq = root / '中文路径 G04.iq'
    block = b''.join(struct.pack('bb', 60 * int(x), 0) * 2 for x in code)
    with iq.open('xb') as f:
        for _ in range(2013):
            f.write(block)
    return iq


def ca_options(root):
    return ['L1CA', ca_recording(root), '--rate', '2046000', '--prns', '4,9',
            '--interval-ms', '20', '--duration-ms', '2013', '--profile']


def l5_code(advance):
    def register(taps, size):
        state = 8191
        for _ in range(size):
            yield state & 1
            state = (state >> 1) | ((state & taps).bit_count() % 2 << 12)

    a = list(register(0x1b, 8190))
    b = list(register(0x16e3, 10230+advance))
    return [1 - 2*(a[i % len(a)] ^ b[i+advance]) for i in range(10230)]


def l5(out):
    data, pilot = map(l5_code, ADVANCE[3])
    blocks = {(i, q): b''.join(struct.pack('bb', 48*i*d, 48*q*p)*3 for d, p in zip(data, pilot, strict=True))
              for i in (1, -1) for q in (1, -1)}
    for ms in range(240):
        phase = ms+7
        bit = -1 if phase//10 % 3 == 1 else 1
        out.write(blocks[bit*NH10[phase % 10], NH20[phase % 20]])


def l2c(out):
    # IS-GPS-200 G03. CM restarts every 20 ms. CL runs continuously on
    # the alternate slots. Four samples per slot give an exact chip edge.
    def chips(state):
        while True:
            yield 52 if state & 1 == 0 else -52
            state = (state >> 1) ^ ((state & 1) * 0o445112474)

    cl = chips(0o220360016)
    for i in range(12):
        cm = chips(0o002747144)
        sign = 1 if i % 2 == 0 else -1
        out.write(b''.join(struct.pack('bb', sign*next(cm), 0)*4 + struct.pack('bb', next(cl), 0)*4
                           for _ in range(10230)))


def components(raw):
    # Reuse waveforms only after checking every byte against the dump that
    # passed the separate, pinned PocketSDR chip-by-chip comparison.
    reference = json.loads((ROOT/'docs/blood/results/components.json').read_bytes())
    require(hashlib.sha256(raw).hexdigest() == reference['dump_sha256'], 'component waveform digest')
    stream = io.BytesIO(raw)
    result = {}
    while header := stream.readline():
        family, prn, primary, wave, overlay = header.decode('ascii').split()
        stream.seek(int(primary), 1)
        samples = stream.read(int(wave))
        signs = stream.read(int(overlay))
        if int(prn) in (4, 7):
            result[family, int(prn)] = (memoryview(samples).cast('b'), memoryview(signs).cast('b'))
    return result


def l1c(out, codes):
    # One sample per TMBOC subchip and six per BOC(1,1) half-chip.
    data, _ = codes['GPS-L1CD', 4]
    pilot, overlay = codes['GPS-L1CP', 4]
    blocks = {(d, p): b''.join(struct.pack('bb', 30*d*data[k//6] + 52*p*x, 0) for k, x in enumerate(pilot))
              for d in (1, -1) for p in (1, -1)}
    for i in range(140):
        out.write(blocks[1 if i % 3 else -1, overlay[i]])


def b1i(out, codes, duration_ms=240):
    geo, _ = codes['BDS-B1I-D2', 4]
    meo, overlay = codes['BDS-B1I-D1', 7]
    blocks = {(d, g): b''.join(struct.pack('bb', 42*d*m + 48*g*x, 0)*3 for m, x in zip(meo, geo, strict=True))
              for d in (1, -1) for g in (1, -1)}
    for ms in range(duration_ms):
        out.write(blocks[overlay[ms % 20], 1 if ms % 4 < 2 else -1])


def generated(root, raw):
    codes = components(raw)
    ca = ca_recording(root)
    cases = {'L1CA': Case('L1CA', str(ca), 2_046_000, '4,9', '--width 1000 --interval-ms 200 --profile')}
    for family, rate, prns, width, interval in [('L1C', 12_276_000, '4,9', 100, 200),
                                                ('L2C', 4_092_000, '3,28', 100, 40),
                                                ('L5', 30_690_000, '3,28', 1000, 40),
                                                ('B1I', 6_138_000, '4,7,63', 1000, 40)]:
        path = root / f'{family}.iq'
        with path.open('xb') as stream:
            if family == 'L1C':
                l1c(stream, codes)
            elif family == 'L2C':
                l2c(stream)
            elif family == 'L5':
                l5(stream)
            else:
                b1i(stream, codes)
            stream.write(b'\x01\x02')  # One additional complex sample after a full interval.
        options = f'--width {width} --interval-ms {interval} --profile'
        cases[family] = Case(family, str(path), rate, prns, options)
    return cases
