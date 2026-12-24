"""Screen DLR RINEX 4 daily files and optionally check archived L5 CNAV fields.

The comparison is for a short recording with one set of orbit and clock data
per PRN. It checks decoded messages only. It never supplies data to the receiver.
"""
import argparse
import gzip
import json
import math
import re
from collections import Counter, defaultdict
from datetime import datetime
from itertools import islice
from pathlib import Path

from l5_accuracy import check, message_index, number

WEEK = 604800
GPS_EPOCH = datetime(1980, 1, 6)
PI = 3.1415926535898  # IS-GPS-705J Table 20-I


def records(path):
    """Yield GPS CNAV records only, in the field order of RINEX 4 Table A10."""
    opener = gzip.open if path.suffix == '.gz' else open
    with opener(path, 'rt', encoding='ascii') as stream:
        header = stream.readline()
        check(header[:9].strip() in ('4.00', '4.01', '4.02') and header[20:21] == 'N'
              and 'RINEX VERSION / TYPE' in header, f'expected RINEX 4 navigation data in {path}')
        check(any(line[60:].strip() == 'END OF HEADER' for line in stream), 'missing end of header')
        for header in stream:
            if not re.fullmatch(r'> EPH G\d{2} CNAV\s*', header):
                continue
            sv = header[6:9]
            lines = list(islice(stream, 9))
            check(len(lines) == 9 and lines[0][:3] == sv and all(line.startswith('    ') for line in lines[1:]),
                  f'incomplete or mismatched {sv} CNAV record')
            toc = datetime.strptime(lines[0][4:23], '%Y %m %d %H %M %S')
            week, sow = divmod(int((toc-GPS_EPOCH).total_seconds()), WEEK)
            fields = []
            for i, line in enumerate(lines):
                # The final row's optional flags are absent on some receivers.
                start, end = (23, 80) if i == 0 else (4, 42 if i == 8 else 80)
                fields.append([number(line[j:j+19].replace('D', 'E')) for j in range(start, end, 19)])
            check(fields[6][1] in range(8), f'invalid health for {sv} at {toc}')
            yield int(sv[1:]), week, sow, fields


def screen(path):
    flags, svs, healthy = Counter(), set(), set()
    for prn, _, _, fields in records(path):
        health = int(fields[6][1])
        flags[f'{health:03b}'] += 1
        svs.add(prn)
        if (health & 1) == 0:
            healthy.add(prn)
    check(svs, f'no GPS CNAV in {path}')
    return dict(file=path.name, prns=sorted(svs), records=sum(flags.values()), flags=flags,
                l5_healthy_records=sum(n for s, n in flags.items() if s.endswith('0')),
                l5_healthy_prns=sorted(healthy))


def page_fields(page, week, r):
    """Pair independent bit extractions (IS-GPS-705J Figs. 20-1–3) with Table A10."""
    bits, kind = page['bits'], page['type']

    def u(first, width):
        return int(bits[first-1:first-1+width], 2)

    def s(first, width, power=0):
        return math.ldexp(u(first, width) - (u(first, 1) << width), power)

    if kind == 10:
        return dict(week=(u(39, 13), week), health=(u(52, 3), r[6][1]), top=(300*u(55, 11), r[3][0]),
                    ura_ed=(s(66, 5), r[6][0]), sqrt_a=(math.sqrt(26559710 + s(82, 26, -9)), r[2][3]),
                    a_dot=(s(108, 25, -21), r[1][0]), dn=(PI*s(133, 17, -44), r[1][2]),
                    dn_dot=(PI*s(150, 23, -57), r[5][1]), m0=(PI*s(173, 33, -32), r[1][3]),
                    e=(u(206, 33)*2**-34, r[2][1]), omega=(PI*s(239, 33, -32), r[4][2]))
    if kind == 11:
        return dict(omega0=(PI*s(50, 33, -32), r[3][2]), i0=(PI*s(83, 33, -32), r[4][0]),
                    omega_dot=(PI*(-2.6e-9 + s(116, 17, -44)), r[4][3]), idot=(PI*s(133, 15, -44), r[5][0]),
                    cis=(s(148, 16, -30), r[3][3]), cic=(s(164, 16, -30), r[3][1]),
                    crs=(s(180, 24, -8), r[1][1]), crc=(s(204, 24, -8), r[4][1]),
                    cus=(s(228, 21, -30), r[2][2]), cuc=(s(249, 21, -30), r[2][0]))
    check(30 <= kind <= 37, f'unsupported MT{kind}')
    values = dict(top=(300*u(39, 11), r[3][0]), ura_ned0=(s(50, 5), r[5][2]),
                  ura_ned1=(u(55, 3), r[5][3]), ura_ned2=(u(58, 3), r[6][3]),
                  af0=(s(72, 26, -35), r[0][0]), af1=(s(98, 20, -48), r[0][1]),
                  af2=(s(118, 10, -60), r[0][2]))
    if kind == 30:
        # Resolve the 8-bit prediction week near the transmission week.
        wnop = week + (u(257, 8)-week+128) % 256 - 128
        values['wnop'] = wnop, r[8][1]
        values['tgd'] = s(128, 13, -35), r[6][2]
        for i, name in enumerate(('isc_l1ca', 'isc_l2c', 'isc_l5i', 'isc_l5q')):
            values[name] = s(141+13*i, 13, -35), r[7][i]
    return values


def compare(path, frames):
    # The same clock epoch can occur more than once in a merged daily product.
    nav = defaultdict(list)
    for prn, week, sow, fields in records(path):
        nav[prn, sow].append((week, fields))
    groups = defaultdict(list)
    for (_, prn), page in message_index(frames).items():
        groups[prn].append(page)
    check(groups, 'no archived CNAV frames')
    result = {}
    for prn, pages in sorted(groups.items()):
        sv = f'G{prn:02d}'
        kinds = Counter(p['type'] for p in pages)
        check({10, 11, 30} <= kinds.keys(), f'{sv} needs MT10, MT11 and MT30')
        # MT10/11 toe and MT30–37 toc must all name the same clock epoch.
        times = set()
        for page in pages:
            offset = {10: 70, 11: 38}.get(page['type'], 60)
            times.add(300*int(page['bits'][offset:offset+11], 2))
        check(len(times) == 1, f'{sv} has inconsistent or changing reference times')
        sow, = times
        candidates = nav[prn, sow]
        check(len(candidates) == 1, f'{sv} at {sow} has {len(candidates)} matching records')
        week, r = candidates[0]
        count = 0
        for page in pages:
            # MT10's week describes transmission, which can be across Sunday from toe.
            check(0 <= page['next_tow_s'] < WEEK, f'{sv} invalid next-message time')
            start = (page['next_tow_s']-6) % WEEK
            shift = (sow-start+WEEK//2)//WEEK
            check(-5400 <= start+shift*WEEK-sow < 5400, f'{sv} outside the nominal fit interval')
            tx_week = week + shift
            fields = page_fields(page, tx_week, r)
            for field, (decoded, expected) in fields.items():
                check(math.isclose(decoded, expected, rel_tol=5.1e-13),
                      f'{sv} MT{page["type"]} {field} differs: {decoded} vs {expected}')
            count += len(fields)
        result[sv] = dict(clock_week=week, toc=sow, top=r[3][0], health=int(r[6][1]),
                          messages=kinds, comparisons=count)
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('daily', type=Path, nargs='+', help='DLR RINEX 4 navigation files (.rnx or .rnx.gz)')
    parser.add_argument('--frames', type=Path, help='desktop/frames.json for one matching day')
    args = parser.parse_args()
    if args.frames and len(args.daily) != 1:
        parser.error('--frames requires exactly one daily file')
    days = [screen(path) for path in args.daily]
    report = dict(daily=days, distinct_prns=len({n for day in days for n in day['prns']}),
                  records=sum(day['records'] for day in days),
                  l5_healthy_records=sum(day['l5_healthy_records'] for day in days))
    if args.frames:
        report['comparison'] = compare(args.daily[0], args.frames)
    print(json.dumps(report, indent=2))
