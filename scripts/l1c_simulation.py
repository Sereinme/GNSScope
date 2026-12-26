"""Generate moving-receiver L1C IQ independently of the Rust decoder and tracker."""
import math
import re

import numpy as np

import gen_cnav2_ldpc
import l2c_synthetic as scene
import s4_reference_pvt as ref
from component_reference import generators
from qa_common import digest, require

FS, RF, IF = 6250000, 1575420000, 95625
START, DURATION = 116154, 23
PRNS = scene.PRNS
PRN_ERRORS = {10: 'Unhealthy', 32: 'MissingBias'}


def bits(n, width):
    n = round(n)
    require(-(1 << (width-1)) <= n < (1 << width), (n, width))
    return format(n % (1 << width), f'0{width}b')


def crc(data):
    n = int(data, 2) << 24
    for k in reversed(range(len(data))):
        if n & (1 << (24+k)):
            n ^= 0x1864cfb << k
    return data + bits(n, 24)


def encoder(source, sf, size):
    # Solve the parity equations once by row reduction. Read the six ICD
    # partitions directly, independently of the Rust sparse decoder tables.
    rows = [0]*size
    for name, dy, dx in [('A', 0, 0), ('B', 0, size), ('C', size-1, 0), ('D', size-1, size),
                         ('E', size-1, size+1), ('T', 0, size+1)]:
        part = source.split(f'H_CNV2_SF{sf}_{name}[][2]')[1].split('};')[0]
        for y, x in re.findall(r'\{\s*(\d+)\s*,\s*(\d+)\s*\}', part):
            rows[dy+int(y)-1] |= 1 << (2*size - dx - int(x))
    for j in range(size):
        bit = 1 << (size-1-j)
        pivot = next(i for i in range(j, size) if rows[i] & bit)
        rows[j], rows[pivot] = rows[pivot], rows[j]
        for i in range(size):
            if i != j and rows[i] & bit:
                rows[i] ^= rows[j]

    def encode(payload):
        data = crc(payload)
        require(len(data) == size, ('CNAV-2 payload', sf, len(data)))
        word = int(data, 2) << size
        return data + ''.join(str((row & word).bit_count() % 2) for row in rows)
    return encode


def bias(prn, pilot):
    return ((19 if pilot else -41) - prn) * 2**-35


def message(env, encoders, prn, eph, tow):
    toi = (tow//18 + 1) % 400
    code = env['LFSR'](51, env['rev_reg'](toi & 255, 8), 0x9f, 8)
    sf1 = bits(toi >> 8, 1) + ''.join(str(int(c < 0) ^ (toi >> 8)) for c in code)
    def field(name):
        _, _, width, scale, _ = ref.FIELDS[name]
        return bits(eph[name] / scale, width)
    orbit = 'toe_s delta_a_m a_dot_mps dn dn_dot m0 e omega node i0 delta_node_rate idot cis cic crs_m crc_m cus cuc'
    sf2 = (field('week') + bits(tow//7200, 8) + field('top_s') + bits(prn == 10, 1) + field('ura_ed')
           + ''.join(map(field, orbit.split())) + field('ura_ned0') + bits(0, 6)
           + ''.join(map(field, ['af0_s', 'af1', 'af2', 'tgd_s']))
           + ''.join(bits(-4096 if prn == 32 or (prn == 3 and p) else bias(prn, p)*2**35, 13)
                     for p in (True, False))
           + '0' + field('wnop8') + '00')
    ion = ''.join(bits(n*2**-scale, 8) for n, scale in zip(eph['iono'], (-30, -27, -24, -24, 11, 14, 16, 16)))
    sf3 = (bits(prn, 8) + bits(1, 6)).ljust(112, '0') + ion + '0'*74
    coded = np.array(list(encoders[0](sf2) + encoders[1](sf3)), dtype=np.int8)
    coded[[11, 87, 302, 623, 1142, 1204, 1432, 1706]] ^= 1
    head = np.array(list(sf1), dtype=np.int8)
    head[15] ^= 1
    return 1-2*np.concatenate([head, coded.reshape(38, 46).T.ravel()])


def propagation(prn, eph, t):
    _, _, _, rho, clock, ion, trop = scene.propagation(eph, t)
    ion *= (60/77)**2
    d = (rho + trop + ion)/ref.C - clock + eph['tgd_s']
    carrier = RF*(clock - (rho + trop - ion)/ref.C)
    return d-bias(prn, False), d-bias(prn, True), carrier


def constellation(folder):
    manifest = folder/'manifest.sha256'
    require(digest(manifest) == '50999353eed4b0ed7b90905cac19aff4d9f48f140fdd5980552458f4797084cb', 'S4 manifest')
    hashes = {name: sha for sha, name in (r.split(maxsplit=1) for r in manifest.read_text().splitlines())}
    data = {}
    for prn in PRNS:
        path = folder/f'G{prn:02}_frames.csv'
        require(digest(path) == hashes[f'target/rc070/round4/reference/{path.name}'], path.name)
        frames = ref.load_frames(path)
        data[prn] = next(ref.decode(group) for _, group in ref.issues(frames))
    return data


def simulate(source, data, path):
    require(digest(source) == gen_cnav2_ldpc.SHA256, 'Pinned PocketSDR sdr_ldpc.c')
    src = source.read_text(encoding='utf-8')
    encoders = encoder(src, 2, 600), encoder(src, 3, 274)
    env = generators()
    rng = np.random.default_rng(800)
    grid = np.arange(100*DURATION+1)/100
    bank = []
    for prn, e in data.items():
        symbols = np.concatenate([message(env, encoders, prn, e, START+j*18) for j in range(2)])
        knots = np.array([propagation(prn, e, t) for t in grid])
        bank.append((env['gen_code_L1CD'](prn), env['gen_code_L1CP'](prn), env['sec_code_L1CP'](prn),
                     symbols, knots))
    # Independent code clocks per component and a common carrier. Negative
    # epochs before the first frame are only a prefix for acquisition.
    n = FS//100
    u = np.arange(n)/n
    with path.open('xb') as stream:
        for i in range(100*DURATION):
            x = rng.standard_normal((n, 2), dtype=np.float32)*12
            time = (scene.T0-START)*100 + i + u
            for d, p, overlay, nav, knots in bank:
                d0, p0, phase = knots[i]
                dd, dp, cycles = knots[i+1] - knots[i]
                a = np.floor((time-100*(d0+u*dd))*len(d)).astype(np.int64)
                b = np.floor((time-100*(p0+u*dp))*len(p)).astype(np.int64)
                symbol, chip = np.divmod(a, len(d))
                ix, sub = np.divmod(b, len(p))
                signal = 3*d[chip]*nav[symbol] + math.sqrt(27)*p[sub]*overlay[ix % 1800]
                angle = math.tau*((phase+IF*i/100) % 1 + u*(cycles+IF/100))
                x[:, 0] += signal*np.cos(angle)
                x[:, 1] += signal*np.sin(angle)
            np.clip(np.rint(x), -128, 127).astype(np.int8).tofile(stream)
