#!/usr/bin/env python3
"""Check L1 C/A dating independently of ranging using the CTTC and LabSat 4 IQ."""

import argparse
import csv
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

from blood_qa import CASES, CTTC, DATA, ROOT, require
from blood_history_qa import records


def check(binary, root, threads):
    env = dict(os.environ, BLOOD_THREADS=str(threads))
    env.pop('GNSSCOPE_RINEX_NAV', None)
    db = root/'clock.sqlite3'

    def call(*args, fail=False):
        p = subprocess.run([binary, *map(str, args)], capture_output=True, env=env, timeout=240)
        require(p.returncode == (2 if fail else 0), (args, p.returncode, p.stderr[:350], p.stdout[-300:]))
        return p.stderr if fail else p.stdout

    def receive(options):
        r = json.loads(call('--run', db, *options))
        require(r['phase'] == 'Complete', r)
        call('--verify', db, r['id'])
        return r

    def timestamps(r, mode, wn, leaps):
        output = root/f"{r['id']}.csv"
        call('--export', db, r['id'], 'solutions', output)
        with output.open() as f:
            rows = list(csv.DictReader(f))
        require(len(rows) == r['summary']['epochs'], 'CSV count')
        h = hashlib.sha256()
        fixes = 0
        count = 0
        for e in records(db, r['id']):
            row = rows[count]
            count += 1
            require(row['sample'] == str(e['sample']), 'sample mismatch')
            if e['candidates']['selected'] is not None:
                fixes += 1
                require(e['short_week'] == wn % 1024, 'incorrect LNAV week')
                require(e['week_conflict'] == (mode == 'conflict'), 'wrong conflict flag')
                if mode == 'resolved':
                    require(e['gps'] == e['system'] == dict(week=wn, tow=e['tow']),
                            ('wrong GPS time', r['id'], e['sample'], e['gps'], e['tow']))
                    epoch = datetime(1980, 1, 6, tzinfo=timezone.utc)
                    utc = epoch + timedelta(weeks=wn, seconds=-leaps, milliseconds=round(e['tow'] * 1000))
                    require(row['utc'] == utc.strftime('%Y-%m-%dT%H:%M:%S.%f')[:-3]+'Z', (mode, row['utc'], utc))
                else:
                    require(e['gps'] is None and e['system'] is None and not row['utc'], 'unsupported UTC')
            else:
                require(e['gps'] is None and not row['utc'], 'UTC without a solution')
            # Every other field, including the raw and filtered candidates,
            # carrier phase, ranges and receiver clock, must be invariant.
            for name in ('gps', 'system', 'week_conflict'):
                del e[name]
            del e['nav_global']['rinex_week_source']
            h.update(json.dumps(e, separators=(',', ':')).encode())
        require(count == len(rows) and fixes == r['summary']['fixes'], 'mismatched epoch or fix count')
        return h.hexdigest()

    sky = CASES['l1ca-sky'].args()[1:]
    iq = Path(sky[1])
    path = root/'带时间的录制.dat'
    path.symlink_to(iq)
    ini = path.with_suffix('.ini')
    sky[1] = path
    original = iq.with_suffix('.ini').read_text()
    lock = '\n[notes]\nUTC_LOCK_TIME=2026-09-07 08:12:48\n'
    variants = [('short', [], ''), ('resolved', ['--week', 2435], ''),
                ('resolved', ['--date', '2026-07-01'], ''), ('resolved', [], lock),
                ('conflict', [], lock.replace('-07 ', '-14 ')), ('short', ['--resolve-ms'], '')]
    proofs = set()
    for n, (mode, extra, timestamp) in enumerate(variants):
        ini.write_text(original+timestamp)
        r = receive(sky+extra)
        require(r['summary']['fixes'] == 81 and r['summary']['frames'] == 153, 'LabSat regression')
        require(('recording_time' in r['config']) == bool(timestamp), 'recording binding')
        require(bool(r['config'].get('resolve_ms')) == ('--resolve-ms' in extra), 'ambiguity switch')
        if timestamp:
            require(r['config']['recording_time']['origin'] == 'Lock', 'lost lock source')
            require('recording_time' not in json.loads(call('--preset', *sky)), 'non-portable preset')
        proofs.add(timestamps(r, mode, 2435, 18))
        print(json.dumps(dict(recording='LabSat', mode=mode, fixes=81, run=n+1)), flush=True)
    require(len(proofs) == 1, 'time source changed the receiver solution')
    for extra in (['--date', '2026-02-29'], ['--date', '2026-07-01', '--week', 2425]):
        call('--receive', *sky, *extra, '--duration-ms', 20, fail=True)
    call('--queue', db, *sky, '--duration-ms', 20)
    ini.write_text(original+lock)
    call('--batch', db, fail=True)
    failed = json.loads(call('--jobs', db))[0]
    require(failed['phase'] == 'Failed' and 'UTC changed' in failed['summary']['detail'], 'stale INI accepted')
    path.unlink()
    ini.unlink()
    for i in range(1, len(variants)+1):
        call('--verify', db, i)

    base = CASES['cttc'].args()[1:]
    del base[base.index('--week'):base.index('--week')+2]
    cttc = root/'reference.iq'
    cttc.symlink_to(base[1])
    base[1] = cttc
    plain = receive(base)
    require(plain['summary']['fixes'] == 750, 'unaided fixes')
    unchanged = timestamps(plain, 'short', 1734, 16)
    require(timestamps(receive(base+['--resolve-ms']), 'short', 1734, 16) == unchanged,
            'integer ambiguity resolution changed clean CTTC measurements')
    call('--receive', 'L5', cttc, '--resolve-ms', '--duration-ms', 20, fail=True)
    nav = root/'brdc0940.13n'
    nav.write_bytes((DATA/CTTC/nav.name).read_bytes())
    (root/'observation.rnx').write_bytes(nav.read_bytes().replace(b'N: GPS NAV DATA', b'O: GPS OBS DATA', 1))
    dated = receive(base)
    require(timestamps(dated, 'resolved', 1734, 16) == unchanged, 'adjacent dating changed measurements')
    for e in records(db, dated['id']):
        info = e['nav_global']
        require(info['rinex_source'] is None, 'used navigation without permission')
        if e['gps']:
            require(info['rinex_week_source'] == str(nav), 'missing matched issue provenance')
    other = root/'second.NAV'
    other.write_bytes(nav.read_bytes())
    ambiguous = receive(base)
    require(timestamps(ambiguous, 'short', 1734, 16) == unchanged, 'arbitrary choice of week file')
    other.unlink()
    # A repeated PRN, Toe and IODE with a different clock is insufficient.
    lines = nav.read_bytes().splitlines(keepends=True)
    header = next(i for i, line in enumerate(lines) if b'END OF HEADER' in line) + 1
    for j in range(header, len(lines), 8):
        lines[j] = lines[j][:22] + b' 1.000000000000D-03' + lines[j][41:]
    nav.write_bytes(b''.join(lines))
    unmatched = receive(base)
    require(timestamps(unmatched, 'short', 1734, 16) == unchanged, 'nonmatching clocks supplied a week')
    # Shift the full week by 1024 in otherwise matching issues. Its ten low
    # bits still match LNAV, but the RINEX clock date contradicts the week.
    real = (DATA/CTTC/nav.name).read_bytes()
    nav.write_bytes(real.replace(b'1.734000000000D+03', b'2.758000000000D+03'))
    require(nav.read_bytes() != real, 'unchanged conflict fixture')
    conflict = receive(base)
    require(timestamps(conflict, 'conflict', 1734, 16) == unchanged, 'conflicting issue changed measurements')
    nav.write_bytes(real)
    env['GNSSCOPE_RINEX_NAV'] = str(nav)
    assisted = set()
    for options in (['--discover-nav'], ['--env-nav'], ['--nav', nav]):
        r = receive(base+options)
        require(r['summary']['fixes'] == 870 and r['summary']['first'] == 52400000, 'assisted regression')
        assisted.add(timestamps(r, 'resolved', 1734, 16))
        matched = 0
        for e in records(db, r['id']):
            info = e['nav_global']
            require(info['rinex_source'] == str(nav), 'wrong assistance source')
            broadcast = any(row['used'] and not row['orbit']['rinex'] for row in e['rows'])
            require(info['rinex_week_source'] == (str(nav) if broadcast else None), 'wrong issue match attribution')
            matched += broadcast
        require(matched == 750, 'broadcast takeover failed')
    require(len(assisted) == 1, 'different fallback selections')
    print(json.dumps(dict(recording='CTTC', autonomous=750, assisted=870, week=1734, sources=3,
                          lab_sky_digest=next(iter(proofs)), unassisted_digest=unchanged)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--threads', type=int, default=4)
    args = parser.parse_args()
    parent = ROOT/'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-clock-') as tmp:
        check(args.binary.resolve(), Path(tmp), args.threads)
