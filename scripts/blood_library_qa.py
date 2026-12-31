#!/usr/bin/env python3
"""Test the actual Blood queue, archive and exporters in a disposable library."""

import argparse
import csv
import io
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import zlib

from blood_qa import CASES, ROOT, require


def exercise(binary, root, recording):
    db = root / 'history 有空格.sqlite3'
    env = dict(os.environ, BLOOD_THREADS='4')

    def call(command, *args, fail=False, library=db):
        p = subprocess.run([binary, '--' + command, library, *map(str, args)], capture_output=True, env=env, timeout=180)
        require(p.returncode == (2 if fail else 0), (command, p.returncode, p.stderr[:500]))
        return p.stderr if fail else p.stdout

    if recording:
        options = [s for s in CASES[recording].args()[1:] if s != '--no-grid'] + ['--profile']
    else:
        iq = root / 'samples 有空格.iq'
        iq.write_bytes(bytes(range(256))*4000)
        options = ['L1CA', iq, '--rate', '2000000', '--prns', '4,9', '--interval-ms', '100', '--duration-ms', '253']
    require(json.loads(call('jobs')) == [], 'new store')
    first = json.loads(call('queue', *options))
    second = json.loads(call('queue', *options))
    third = json.loads(call('queue', *options))
    require([first['id'], second['id'], third['id']] == [1, 2, 3], 'stable run ids')
    call('cancel', 2)
    call('first', 3)
    call('cancel', 2, fail=True)
    with sqlite3.connect(db) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'sqlite integrity')
        rows = conn.execute('select id,phase from jobs order by priority,id').fetchall()
        require(rows == [(3, 'Queued'), (1, 'Queued'), (2, 'Cancelled')], rows)
        conn.execute("update jobs set phase='Running' where id=1")
    require(json.loads(call('jobs'))[-1]['phase'] == 'Interrupted', 'stale worker at restart')
    run = json.loads(call('batch'))
    summary = run['summary']
    require(run['id'] == 3 and run['phase'] == 'Complete' and summary['samples'] == summary['total'], run)
    require(call('batch') == b'', 'empty queue')
    call('cancel', 3, fail=True)
    call('first', 3, fail=True)
    call('verify', 3)
    archive = db.with_name(db.name+'.run-3')
    index = (archive/'index').read_bytes()
    payload = (archive/'records').read_bytes()
    marks = list(map(json.loads, index.splitlines()))
    header = marks.pop(0)
    require(header['version'] == 2 and header['config'] == run['config'] and zlib.crc32(index) == summary['index_crc'], 'index binding')
    require(len(marks) == summary['epochs'] and len(payload) == summary['bytes'], 'archive lengths')
    with subprocess.Popen([binary, '--jsonl', *options], stdout=subprocess.PIPE, env=env) as direct, \
            subprocess.Popen([binary, '--replay', db, '3'], stdout=subprocess.PIPE, env=env) as replay:
        for m in marks:
            block = payload[m['offset']:m['offset']+m['size']]
            require(zlib.crc32(block) == m['crc'], 'record checksum')
            plain = zlib.decompress(block)
            require(len(plain) == m['plain'] and plain+b'\n' == direct.stdout.readline() == replay.stdout.readline(), 'epoch replay')
            epoch = json.loads(plain)
            require(m['gps'] == epoch['gps'] and m['scans'] == len(epoch['peaks']), 'indexed GPS time and scans')
            require(len(m['stamps'] or []) == len(epoch['events']), 'indexed events')
            for trace in m['traces']:
                row = next(r for r in epoch['rows'] if r['prn'] == trace['prn'])
                component = row['data'] if trace['part'] == row['data']['key']['part'] else row['pilot']
                require(component['segment'] == trace['segment'] and component['reading']['cn0'] == trace['cn0'], 'tracking trace')
                require(trace['range'] == row['range'] and trace['residual'] == row['residual'], 'missing observables')
        require(not direct.stdout.read() and not replay.stdout.read() and direct.wait() == replay.wait() == 0, 'extra epochs')
    require(json.loads(call('replay', 3, 0))['sample'] == marks[0]['sample'], 'seek first')
    require(json.loads(call('replay', 3, summary['samples']+1))['sample'] == marks[-1]['sample'], 'seek last')
    if not recording:
        require([m['sample'] for m in marks] == [200000, 400000, 506000], 'exact short tail')
        iq.unlink()
    call('verify', 3)
    if not recording:
        # Recreate both historical index shapes in our generated sandbox.
        for extended in (False, True):
            extra = {'traces', 'raw', 'smoothed', 'filtered', 'selected', 'pdop'}
            if not extended:
                extra.update(('gps', 'scans', 'stamps'))
            rows = [index.splitlines()[0].replace(b'"version":2', b'"version":1', 1)]
            rows.extend(json.dumps({k: v for k, v in m.items() if k not in extra}, separators=(',', ':')).encode() for m in marks)
            legacy = b'\n'.join(rows)+b'\n'
            (archive/'index').write_bytes(legacy)
            with sqlite3.connect(db) as conn:
                conn.execute('update jobs set result=? where id=3', (json.dumps(dict(summary, index_crc=zlib.crc32(legacy))),))
            call('verify', 3)
            require((archive/'index').read_bytes() == legacy, 'read-only index compatibility')
        (archive/'index').write_bytes(index)
        with sqlite3.connect(db) as conn:
            conn.execute('update jobs set result=? where id=3', (json.dumps(summary),))
    counts = {}
    for kind in ('observations', 'solutions', 'frames', 'events', 'symbols', 'acquisition'):
        dest = root/(kind+'.csv')
        call('export', 3, kind, dest)
        data = dest.read_bytes()
        call('export', 3, kind, dest, fail=True)
        require(dest.read_bytes() == data, 'replacement')
        reader = csv.DictReader(io.StringIO(data.decode('utf8')))
        rows = 0
        used = 0
        ranges = 0
        for row in reader:
            require(None not in row and None not in row.values() and row['run_id'] == '3', (kind, row))
            require(float(row['elapsed_s']) == int(row['sample']) / run['config']['rate'], (kind, row))
            if kind == 'observations':
                used += row['used'] == 'true'
                ranges += bool(row['pseudorange_m'])
                require(row['used'] != 'true' or row['range_status'] == 'Available', row)
            rows += 1
        if kind == 'observations':
            require(used == summary['used'] and ranges == summary['ranges'], (used, ranges))
        counts[kind] = rows
        dest.unlink()
    require(counts['solutions'] == len(marks) and counts['frames'] == summary['frames'], counts)
    for file, raw in (('index', index), ('records', payload)):
        target = archive/file
        for damage in (raw[:-1], raw[:len(raw)//2]+bytes([raw[len(raw)//2] ^ 1])+raw[len(raw)//2+1:]):
            target.write_bytes(damage)
            call('verify', 3, fail=True)
            call('export', 3, 'solutions', root/'incomplete.csv', fail=True)
            require(not (root/'incomplete.csv').exists(), 'partial export')
        target.write_bytes(raw)
    call('verify', 3)
    other = root/'other.sqlite3'
    with sqlite3.connect(other) as conn:
        conn.execute('create table analysis_runs(id integer primary key)')
    before = other.read_bytes()
    call('jobs', fail=True, library=other)
    require(before == other.read_bytes(), 'foreign database changed')
    call('run', 'L1CA', root/'missing.iq', fail=True)
    require(json.loads(call('jobs'))[0]['phase'] == 'Failed' and json.loads(call('jobs'))[1] == run, 'immutable completed run')
    print(json.dumps(dict(case=recording or 'generated', bytes=len(payload), **counts)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--recording', choices=CASES)
    args = parser.parse_args()
    parent = ROOT/'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-database-') as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.recording)


if __name__ == '__main__':
    main()
