"""Independent D1 transmitter. Move BKG elements to a BDT week boundary."""
import gzip
import math

import numpy as np

from component_reference import generators
from qa_common import digest, require

C = 299792458.
RF = 1561098000.
OMEGA = 7.292115e-5
FS = 5_000_000
IF = -170375
PRNS = (6, 7, 8, 9, 10, 11, 13, 14)
TOE = 604768
START = 604769.5
RX = 6378137. * np.array([math.cos(math.radians(130)), math.sin(math.radians(130)), 0.])


def elements(path):
    require(digest(path) == '6d04dcd6af5c8af08728ce8b164d7dcc6a32bd603df21b3c1eb40cce7085a837', 'BKG NAV file')
    with gzip.open(path, 'rt', encoding='ascii') as stream:
        lines = stream.read().splitlines()
    out = {}
    for i, line in enumerate(lines):
        if not line.startswith('C') or line[3:23] != ' 2017 08 28 01 00 00':
            continue
        prn = int(line[1:3])
        if prn not in PRNS:
            continue
        fields = [float(row[k:k+19]) for j, row in enumerate(lines[i:i+8])
                  for k in range(23 if j == 0 else 4, len(row.rstrip()), 19)]
        require(len(fields) == 29 and fields[11] == 90000 and fields[21] == 608 and fields[24] == 0, prn)
        out[prn] = fields
    require(sorted(out) == list(PRNS), 'Incomplete reference constellation')
    return out


def bits(value, width):
    n = round(value)
    require(-(1 << (width-1)) <= n < (1 << width), (value, width))
    return format(n % (1 << width), f'0{width}b')


def encode(data):
    # Polynomial division, then alternate bits from the two systematic words.
    def block(s):
        n = int(s, 2) << 4
        for j in reversed(range(11)):
            if n & (16 << j):
                n ^= 19 << j
        return s + bits(n, 4)
    require(len(data) == 224, 'D1 payload')
    wire = data[:15] + block(data[15:26])
    for i in range(26, 224, 22):
        wire += ''.join(a+b for a, b in zip(block(data[i:i+11]), block(data[i+11:i+22])))
    return wire


def d1(prn, v):
    # Shift the reference week time while preserving the original longitude
    # of the ascending node in the Earth-fixed frame. Use the unshifted RINEX
    # elements for the independent signal generator below.
    raw = v.copy()
    raw[13] = math.remainder(v[13] + OMEGA * (TOE-v[11]), math.tau)

    def fields(*spec):
        return ''.join(bits(raw[abs(i)] / (math.pi if i < 0 else 1) * 2**-exp, width)
                       for i, width, exp in spec)

    toe = bits(TOE / 8, 17)
    # Negative controls have valid parity. C08 is unhealthy, C10 has no
    # accuracy prediction and C13 reports the wrong full week.
    sf1 = (bits(prn == 8, 1) + bits(v[28], 5) + bits(15 if prn == 10 else 0, 4)
           + bits(607 if prn == 13 else 608, 13) + toe + bits(v[25] * 1e10, 10) + '0'*74
           + fields((2, 11, -66), (0, 24, -33), (1, 22, -50), (3, 5, 0)))
    sf2 = fields((-5, 16, -43), (7, 18, -31), (-6, 32, -31), (8, 32, -33),
                 (9, 18, -31), (16, 18, -6), (4, 18, -6), (10, 32, -19)) + toe[:2]
    sf3 = toe[2:] + fields((-15, 32, -31), (12, 18, -31), (-18, 24, -43), (14, 18, -31),
                           (-19, 14, -43), (-13, 32, -31), (-17, 32, -31))
    frames = []
    for j, part in enumerate((sf1, sf2, sf3, '', '', '')):
        head = bits(0x712, 11) + '0000' + bits(j % 5 + 1, 3) + bits((604770 + j*6) % 604800, 20)
        frames.append(encode((head + part).ljust(224, '0')))
    wire = np.array([1 if b == '0' else -1 for b in ''.join(frames)], dtype=np.int8)
    wire[337] *= -1  # One correctable error in SF2, on every channel.
    return wire


def delay(v, receive):
    """Satellite clock reading to receiver offset, including a dry/wet atmosphere."""
    tau = .1
    for _ in range(4):
        dt = receive - tau - TOE
        m = v[6] + (math.sqrt(3.986004418e14) / v[10]**3 + v[5]) * dt
        e = m
        for _ in range(8):
            e = m + v[8]*np.sin(e)
        angle = np.arctan2(np.sqrt(1-v[8]**2)*np.sin(e), np.cos(e)-v[8]) + v[17]
        sin2, cos2 = np.sin(2*angle), np.cos(2*angle)
        u = angle + v[7]*cos2 + v[9]*sin2
        radius = v[10]**2 * (1-v[8]*np.cos(e)) + v[16]*cos2 + v[4]*sin2
        inc = v[15] + v[19]*dt + v[12]*cos2 + v[14]*sin2
        node = v[13] + v[18]*dt - OMEGA*(v[11]+dt+tau)
        x, y = radius*np.cos(u), radius*np.sin(u)
        sv = np.stack((x*np.cos(node)-y*np.cos(inc)*np.sin(node),
                       x*np.sin(node)+y*np.cos(inc)*np.cos(node), y*np.sin(inc)), -1)
        los = sv - RX
        rho = np.linalg.norm(los, axis=-1)
        tau = rho / C
    clock = v[0] + dt*(v[1]+dt*v[2]) - 4.442807309e-10*v[8]*v[10]*np.sin(e) - v[25]
    sin_el = (los @ RX) / (6378137. * rho)
    require(np.min(sin_el) > 0.2, 'Below mask')
    return tau - clock + 2.42 / sin_el / C


def simulate(path, output):
    env = generators()
    rng = np.random.default_rng(608)
    data = elements(path)
    grid = np.arange(0, 32.01, .01)
    signals = [(env['gen_code_B1I'](prn), env['sec_code_B1I'](prn), d1(prn, v),
                delay(v, START + grid)) for prn, v in data.items()]
    with output.open('xb') as stream:
        for start in range(0, 32*FS, FS//10):
            t = (start + np.arange(FS//10)) / FS
            x = (rng.normal(size=t.size) + 1j*rng.normal(size=t.size))*10
            for code, nh, symbols, delays in signals:
                lag = np.interp(t, grid, delays)
                chip = np.floor((t - 0.5 - lag)*2046000).astype(np.int64)
                ms = chip // 2046
                nav = symbols[ms//20] * nh[ms % 20]
                x += 5 * nav * code[chip % 2046] * np.exp(2j*np.pi*(IF*t - RF*lag))
            np.clip(np.rint(x.view(np.float64)), -128, 127).astype(np.int8).tofile(stream)
    return data
