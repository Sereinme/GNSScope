#!/usr/bin/env python3
"""Check deterministic example sources, simulated provenance and GPS geometry."""

import argparse
from collections import Counter, defaultdict
import csv
import io
import json
import math
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zlib

from blood_qa import ROOT, db_session, lnav, require, rms


def trajectory(t):
    lat, lon = math.radians(31.2), math.radians(121.5)
    lon += (1.5*t + 0.5*math.sin(0.8*t))/(6378137*math.cos(lat))
    lat += 4*math.sin(0.4*t)/6352520
    eccentricity = 1 - (1 - 1/298.257223563)**2
    r = 6378137/math.sqrt(1 - eccentricity*math.sin(lat)**2)
    return ((r + 28)*math.cos(lat)*math.cos(lon), (r + 28)*math.cos(lat)*math.sin(lon),
            (r*(1 - eccentricity) + 28)*math.sin(lat))


def demo(epochs):
    errors = {name: [] for name in ['raw', 'smoothed', 'kalman']}
    symbols = defaultdict(list)
    events, svs = Counter(), set()
    grids = 0
    for i, e in enumerate(epochs, 1):
        require(e['sample'] == 400000*i and len(e['rows']) == 8, 'publication boundary')
        require(len(e['spectrum']) == 256 and e['iq']['samples'] == 4000, 'monitor window')
        for peak in e['peaks']:
            require(len(peak['grid']) == 256 * 41, 'PCPS grid')
            require(peak['detected'] == (i != 1), 'unexpected acquisition decision')
            grids += 1
        for event in e['events']:
            events[event['kind']] += 1
            if event['kind'] in ('Loss', 'Recovered'):
                require(event['key']['prn'] == 16 and event['sample'] == (52 if event['kind'] == 'Loss' else 64)*400000,
                        'G16 transition')
        for symbol in e['symbols']:
            symbols[symbol['key']['prn'], symbol['segment']].append(symbol)
        for f in e['frames']:
            prn = f['key']['prn']
            svs.add(prn)
            words = lnav(f, 4000000)
            require(int(words[7][:8], 2) == prn and int(words[7][8:], 2)*16 == 172800, 'IODC or Toc')
            bits = ''.join('1' if s['soft'] < 0 else '0' for s in symbols[prn, f['segment']])
            require(bits == f['bits'], 'raw frame does not match its soft symbols')
        fix = e['candidates']
        if i <= 20:
            require(fix['selected'] is None and not e['ranges'], 'premature fix')
            continue
        lost = 52 <= i < 64
        require(e['locks'] == e['ranges'] == 8 - lost and fix['selected'] == 'Kalman', 'satellite admission')
        require(e['gps']['week'] == 2447 and abs(e['gps']['tow']-172798-i/10) < 1e-7, 'time')
        for row in e['rows']:
            if row['prn'] == 16:
                require((row['data']['state'] == 'Lost') == lost, 'loss interval')
                require(row['data']['segment'] == 1 + (i >= 64) and not row['frames'], 'invalid segment carryover')
            if row['used']:
                require(row['el'] >= math.radians(12) and len(row['data']['profile']) == 21, 'mask or taps')
        for key in errors:
            require(fix[key]['count'] == 7-lost and fix[key]['velocity'], 'candidate coverage')
            errors[key].append(math.dist(trajectory(i/10), [fix[key]['ecef'][k] for k in 'xyz']))
    require(grids == 12 and svs == {3, 7, 11, 19, 22, 26, 31}, 'grids or clock frames')
    require((events['Acquired'], events['Loss'], events['Recovered'], events['Message']) == (8, 1, 1, 7), events)
    for batch in symbols.values():
        require([v['index'] for v in batch] == list(range(batch[0]['index'], batch[-1]['index']+1)), 'bit gap')
    require(all(len(v) == 100 and max(v) < 1.1 for v in errors.values()), 'trajectory')
    return {k: rms(v) for k, v in errors.items()}


def sky_index(call, db, epochs, run):
    path = Path(f'{db}.run-1')/'index'
    original = path.read_bytes()
    header, *lines = original.splitlines(keepends=True)
    marks = list(map(json.loads, lines))
    require(len(marks) == len(epochs), 'sky timeline length')
    for m, e in zip(marks, epochs):
        expected = [dict(prn=r['prn'], segment=r['data']['segment'], part='Ca', az=r['az'], el=r['el'])
                    for r in e['rows'] if r['data']['state'] == 'Locked' and r['az'] is not None and
                    r['el'] is not None and 0 <= r['el'] <= math.pi/2]
        require(m.get('sky', []) == expected and len(expected) == sum(r['used'] for r in e['rows']), 'sky geometry')
        require(m['rms_dbfs'] == e['rms_dbfs'] and math.isfinite(m['rms_dbfs']), 'input power')
    # A historical index may contain no sky column. An explicit null or a
    # different PRN/segment must fail even with a recalculated index CRC.
    def install(raw):
        path.write_bytes(raw)
        with db_session(db) as conn:
            summary = dict(run['summary'], index_crc=zlib.crc32(raw))
            conn.execute('update jobs set result=? where id=1', (json.dumps(summary),))

    for mode in ('old', 'null', 'segment', 'angle', 'missing-power', 'null-power', 'altered-power'):
        changed = list(map(json.loads, lines))
        if mode == 'old':
            for m in changed:
                m.pop('sky', None)
                del m['rms_dbfs']
        elif mode == 'missing-power':
            del changed[1]['rms_dbfs']
        elif mode == 'null-power':
            changed[1]['rms_dbfs'] = None
        elif mode == 'altered-power':
            changed[1]['rms_dbfs'] += 1
        elif mode == 'null':
            changed[-1]['sky'] = None
        elif mode == 'segment':
            changed[-1]['sky'][0]['segment'] += 1
        else:
            changed[-1]['sky'][0]['az'] += 0.1
        raw = header + b''.join((json.dumps(m)+'\n').encode() for m in changed)
        install(raw)
        call('--verify', db, 1, fail=mode not in ('old', 'missing-power'))
        require(path.read_bytes() == raw, 'geometry upgrade modified the index')
    install(original)
    call('--verify', db, 1)


def check(binary, root, threads):
    db = root/'examples.sqlite3'

    def call(*args, fail=False):
        p = subprocess.run([binary, *map(str, args)], capture_output=True, timeout=120,
                           env=dict(os.environ, BLOOD_THREADS=str(threads)))
        require(p.returncode == (2 if fail else 0), (args, p.returncode, p.stderr[:500]))
        return p.stdout

    manifest = (ROOT/'blood/desktop/package.blood').read_text(encoding='utf-8')
    version = re.search(r'^\s+version: "([^"]+)"', manifest, re.MULTILINE).group(1)
    require(call('--version').decode().strip() == f'GNSScope {version}', 'manifest version')
    usage = call('--help').decode()
    require(all(term in usage for term in [version, '--example demo', '--policy strict', '--rune-import', '--plot']), 'help')
    for action in ['--batch', '--jobs', '--ui']:
        call(action, db, 'unexpected', fail=True)
    for action in ['--cancel', '--first', '--delete', '--verify', '--incidents']:
        call(action, db, '1', 'unexpected', fail=True)
    require(not db.exists(), 'unexpected arguments created a library')
    for i, (source, n) in enumerate([('demo', 120), ('reference', 60), ('zero', 20)], 1):
        args = ['--example', source]
        preset = json.loads(call('--preset', *args))
        require(preset['example'] == source.title() and preset['file'] == 'gnsscope://'+source, source)
        run = json.loads(call('--run', db, *args))
        require(run['id'] == i and run['config'] == preset and run['phase'] == 'Complete', run)
        call('--verify', db, i)
        data = call('--replay', db, i)
        require(call('--jsonl', *args, '--serial', '--chunk-ms', '7') == data, 'source depends on read size or threads')
        epochs = list(map(json.loads, data.splitlines()))
        require(len(epochs) == n and all(e['example'] == source.title() for e in epochs), source)
        fixed = [e['sample'] for e in epochs if e['candidates']['selected']]
        counts = json.loads(call('--summary', *args))
        require(counts == dict(samples=epochs[-1]['total'], epochs=n,
                               scans=sum(len(e['peaks']) for e in epochs),
                               frames=sum(len(e['frames']) for e in epochs),
                               symbols=sum(len(e['symbols']) for e in epochs),
                               ranges=sum(e['ranges'] for e in epochs),
                               used=sum(r['used'] for e in epochs for r in e['rows']),
                               fixes=len(fixed), first_fix_sample=fixed[0] if fixed else None,
                               policy='Strict', research_only=False, simulated=True), counts)
        dest = root/f'{source}.csv'
        call('--export', db, i, 'solutions', dest)
        with dest.open() as f:
            rows = list(csv.DictReader(f))
        require(len(rows) == n and all(row['simulated'] == 'true' and not row['rune_id'] for row in rows), 'CSV provenance')
        if source == 'demo':
            error = demo(epochs)
            log = list(map(json.loads, call('--incidents', db, i).splitlines()))
            require(len(log) == sum(len(e['events']) for e in epochs) and all(row['simulated'] for row in log), 'demo log')
            loss, = [row['event'] for row in log if row['event']['incident'] == 'Confirmed']
            require(loss['row'] == dict(epoch=51, slot=0) and loss['before'] == 50 and loss['after'] == 63, 'G16 loss')
            details = list(map(json.loads, call('--incidents', db, i, '--evidence').splitlines()))
            prior, = [row.pop('evidence')['prior'] for row in details if 'evidence' in row]
            raw = next(row['data']['reading'] for row in epochs[50]['rows'] if row['prn'] == 16)
            require(details == log and prior == dict(epoch=50, sample=epochs[50]['sample'], state='Locked',
                    acquiring=False, cn0=raw['cn0'], doppler=raw['hz'], lock=raw['lock'], dll=raw['error']), 'prior channel')
            call('--incidents', db, i, '--invalid', fail=True)
            restored, = [row['event'] for row in log if row['event']['incident'] == 'Restored']
            require(restored['row'] == dict(epoch=63, slot=1) and restored['prn'] == 16, 'G16 restoration')
            call('--probe-ui', db, i, 8)
            sky_index(call, db, epochs, run)
            for index in ('-1', '120', 'missing'):
                call('--render', db, root/'invalid.png', 1, 'overview', 1440, 900, 'zh', 'dark', 16,
                     '--epoch', index, fail=True)
            require(not (root/'invalid.png').exists(), 'invalid epoch produced a screenshot')
            for invalid in ('C16', 'G32', '33', '16,3', '-1', 'G00', 'g+16'):
                call('--render', db, root/'invalid.png', 1, 'tracking', 1440, 900, 'zh', 'dark', invalid,
                     '--epoch', 51, fail=True)
                require(not (root/'invalid.png').exists(), 'invalid satellite produced a screenshot')
            captures = []
            for index in (39, 51, 63):
                output = root/f'overview-{index}.png'
                call('--render', db, output, 1, 'overview', 1440, 900, 'zh', 'dark', 16, '--epoch', index)
                captures.append(output.read_bytes())
            require(len(set(captures)) == 3, 'renderer ignored the lock, loss and recovery epochs')
            tagged = root/'G16.png'
            call('--render', db, tagged, 1, 'overview', 1440, 900, 'zh', 'dark', 'g16', '--epoch', 51)
            require(tagged.read_bytes() == captures[1], 'prefixed PRN selected a different satellite')
            modes = []
            for mode in ('rows', 'overlay', 'bars'):
                image = root/f'{mode}.png'
                call('--render', db, image, 1, 'overview-'+mode, 1440, 900, 'zh', 'dark', 'G16', '--epoch', 51)
                modes.append(image.read_bytes())
            require(modes[0] == captures[1] and len(set(modes)) == 3, 'fresh overview or a C/N0 mode changed')
            preview, chosen = root/'preview.png', root/'preview-selected.png'
            call('--render', db, preview, 0, 'preview', 1280, 800, 'en', 'light')
            call('--render', db, chosen, 0, 'preview', 1280, 800, 'en', 'light', 'G16', '--epoch', 39)
            require(preview.read_bytes() == chosen.read_bytes(), 'default preview or empty Back history changed')
            call('--render', db, root/'loss.png', 1, 'loss', 1440, 900, 'zh', 'dark', 'G16', '--epoch', 51)
            require(json.loads(call('--jobs', db)) == [run], 'rendering changed the replay')
        elif source == 'reference':
            for prn, offset in ((4, 0), (21, -125000)):
                scan = list(csv.DictReader(io.StringIO(call('--scan', *args, '--prns', f'G{prn:02}', '--if', offset).decode())))
                require(len(scan) == 1 and int(scan[0]['prn']) == prn and scan[0]['detected'] == 'true', 'reference lock')
                require(float(scan[0]['doppler_hz']) == 2500 and abs(4000-int(scan[0]['lag'])-132*4000/1023) < 1, scan)
            require(epochs[-1]['locks'] == 1 and abs(epochs[-1]['rows'][0]['doppler']-2500) < 0.5, 'reference PLL')
            require(not any(e['ranges'] or e['frames'] for e in epochs), 'unmodulated signal reported navigation')
        else:
            require(not call('--incidents', db, i), 'invented lock events')
            require(all(e['locks'] == e['ranges'] == 0 and e['spectrum'] == [-120.0]*256 and not e['events']
                        for e in epochs), 'zero-input detection')
    for args in (['demo', '--rate', 5000000], ['reference', '--prns', '1,2'], ['zero', '--duration-ms', 0],
                 ['reference', '--nav', 'external.nav'], ['zero', '--discover-nav'], ['demo', '--week', 2447]):
        call('--receive', '--example', *args, fail=True)
    report = root/'report.html'
    result = json.loads(call('--compare', db, '1,2,3', report))
    require(all(r['run']['declared_origin'] == 'Synthetic' for r in result['rows']), 'study provenance')
    call('--compare', db, '1,2', '-', '--origins', 'recorded,unknown', fail=True)
    call('--recompute-report', db, report, root/'check.html')
    require(report.read_bytes() == (root/'check.html').read_bytes(), 'failed recomputation')
    print(json.dumps(dict(threads=threads, epochs=[120, 60, 20], fixes=100, grids=12, frames=7, rms_m=error)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--threads', type=int, default=4)
    args = parser.parse_args()
    parent = ROOT/'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-examples-') as tmp:
        check(args.binary.resolve(), Path(tmp), args.threads)
