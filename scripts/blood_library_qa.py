#!/usr/bin/env python3
"""Test the actual Blood queue, archive and exporters in a disposable library."""

import argparse
import csv
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zlib

from blood_qa import CASES, ROOT, db_session, require


def cm_telemetry(payload, marks, kind):
    for m in marks:
        e = json.loads(zlib.decompress(payload[m['offset']:m['offset']+m['size']]))
        for item in e['rows' if kind == 'observations' else 'symbols']:
            s = (item.get('cm') or {}) if kind == 'observations' else item
            quality = s.get('cm') or {}
            carrier = quality.get('cl') or {}
            expected = dict(soft=s.get('soft'), ratio=quality.get('ratio'), jitter_cm_chips=quality.get('jitter'),
                            cl_phase=carrier.get('phase'), cl_center_sample=carrier.get('center_sample'),
                            cl_origin_sample=carrier.get('origin_sample'), cl_cycles=carrier.get('cycles'),
                            cl_split_hz=carrier.get('split_hz'))
            if kind == 'symbols':
                expected.update(doppler_hz=quality.get('hz'), cn0_dbhz=quality.get('cn0'), index=s['index'],
                                start_sample=s['origin'], segment=s['segment'])
            else:
                expected.update(frames=item['frames'])
            yield expected


def interrupted_writes(call, db, queued, index, payload, marks):
    # Recreate each possible stop in Writer.append on a fresh copy. The
    # record precedes its index line. Only the closing newline publishes it.
    n = queued['id']
    end = marks[-1]['offset']
    prefix = b''.join(index.splitlines(keepends=True)[:-1])
    replay = call('replay', n).splitlines(keepends=True)
    seed = db.read_bytes()
    for label, entries, records, count in [
        ('partial-record', prefix, payload[:end + 1], 2),
        ('unindexed-record', prefix, payload, 2),
        ('partial-mark', index[:len(prefix) + 1], payload, 2),
        ('no-newline', index[:-1], payload, 2),
        ('published', index, payload, 3),
        ('short-published-record', index, payload[:-1], 0),
        ('bad-published-crc', index, payload[:-1] + bytes([payload[-1] ^ 1]), 0),
    ]:
        copy = db.with_name(label + '.sqlite3')
        copy.write_bytes(seed)
        with db_session(copy) as conn:
            conn.execute("update jobs set phase='Running',result=? where id=?", (json.dumps(queued['summary']), n))
        folder = Path(f'{copy}.run-{n}')
        folder.mkdir()
        (folder/'index').write_bytes(entries)
        (folder/'records').write_bytes(records)
        job = json.loads(call('jobs', library=copy))[0]
        require(job['id'] == n and job['phase'] == 'Interrupted', (label, 'restart'))
        if count:
            verified = call('verify', n, library=copy).strip()
            require(verified == f'Verified {count} epochs'.encode(), (label, verified))
            require(call('replay', n, library=copy) == b''.join(replay[:count]), (label, 'replay'))
            require(call('replay', n, marks[-1]['sample'], library=copy) == replay[count - 1], (label, 'last'))
        else:
            call('verify', n, fail=True, library=copy)
            call('replay', n, fail=True, library=copy)
        dest = copy.with_suffix('.jsonl')
        call('export', n, 'jsonl', dest, fail=True, library=copy)
        require(not dest.exists(), (label, 'interrupted export'))
        if count == len(marks):
            call('delete', n, library=copy)
            require(not folder.exists(), (label, 'complete prefix retained'))
        else:
            call('delete', n, fail=True, library=copy)
            require((folder/'index').read_bytes() == entries and (folder/'records').read_bytes() == records and
                    json.loads(call('jobs', library=copy))[0] == job, (label, 'unverified bytes removed'))
    require(db.read_bytes() == seed, 'restart fixtures mutated original library')


def deletion(call, root, db, run, archive, index, payload):
    # Generated sandbox only. A normal library has no permission to clean
    # arbitrary files in an archive directory, even when they share a suffix.
    original = root/'samples 有空格.iq'
    original.write_bytes(b'replaced input')
    sibling = archive/'report.html'
    sibling.write_bytes(b'keep')
    paths = [archive/'index', archive/'records']
    for path in paths:
        src = root/(path.name + '.bak')
        path.rename(src)
        path.symlink_to(src)
        call('delete', 3, fail=True)
        require(path.is_symlink() and src.exists(), 'symlink deleted')
        path.unlink()
        os.link(src, path)
        call('delete', 3, fail=True)
        require(path.samefile(src), 'hardlink deleted')
        path.unlink()
        src.rename(path)
    other = root/'misplaced'
    archive.rename(other)
    archive.symlink_to(other, target_is_directory=True)
    call('delete', 3, fail=True)
    require(archive.is_symlink(), 'linked directory removed')
    archive.unlink()
    call('delete', 3, fail=True)
    other.rename(archive)
    bad = index.replace(b'"id":3', b'"id":7', 1)
    require(bad != index, 'binding fixture')
    for path, raw, changed in [(paths[0], index, bad), (paths[1], payload, b'X'+payload[1:]), (paths[1], payload, payload+b'X')]:
        path.write_bytes(changed)
        if path == paths[0]:
            with db_session(db) as conn:
                conn.execute('update jobs set result=? where id=3', (json.dumps(dict(run['summary'], index_crc=zlib.crc32(changed))),))
        call('delete', 3, fail=True)
        require(path.read_bytes() == changed, 'corrupt bytes removed')
        path.write_bytes(raw)
        with db_session(db) as conn:
            conn.execute('update jobs set result=? where id=3', (json.dumps(run['summary']),))
    require(json.loads(call('jobs'))[1] == run, 'invalid archive deleted')
    call('verify', 3)
    call('delete', 3, 'unexpected', fail=True)
    call('delete', 999, fail=True)
    call('delete', 4)
    call('delete', 3)
    call('delete', 2)
    call('delete', 1)
    require(json.loads(call('jobs')) == [], 'remaining run')
    require(original.read_bytes() == b'replaced input' and sibling.read_bytes() == b'keep', 'foreign file deleted')
    require(not any(p.exists() for p in paths), 'archive cleanup')
    replacement = json.loads(call('queue', '--example', 'demo'))
    require(replacement['id'] == 5, 'retired ID reused')
    call('delete', 5, fail=True)
    require(json.loads(call('jobs')) == [replacement], 'queued run deleted')
    call('batch')
    call('delete', 5)
    require(not Path(f'{db}.run-5').exists(), 'empty directory retained')
    with db_session(db) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'integrity after deletion')
        conn.execute("update preferences set value='bad' where name='library.last_deleted'")
    call('queue', '--example', 'demo', fail=True)
    require(json.loads(call('jobs')) == [], 'bad ID floor accepted')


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
    for cmd, args in [('replay', [1]), ('verify', [1]), ('incidents', [1]), ('render', [root/'missing.png', 1]),
                      ('plot', [1, 'cn0', root/'missing.json']), ('compare', ['1,2', '-']), ('first', [1]),
                      ('cancel', [1]), ('export', [1, 'solutions', root/'missing.csv'])]:
        call(cmd, *args, fail=True)
    require(not db.exists() and not list(root.glob('missing.*')), 'missing library was created during lookup')
    require(json.loads(call('jobs')) == [], 'new store')
    first = json.loads(call('queue', *options))
    second = json.loads(call('queue', *options))
    third = json.loads(call('queue', *options))
    require([first['id'], second['id'], third['id']] == [1, 2, 3], 'stable run ids')
    call('cancel', 2)
    call('first', 3)
    call('cancel', 2, fail=True)
    with db_session(db) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'sqlite integrity')
        rows = conn.execute('select id,phase from jobs order by priority,id').fetchall()
        require(rows == [(3, 'Queued'), (1, 'Queued'), (2, 'Cancelled')], rows)
        conn.execute("update jobs set phase='Running' where id=1")
    before = db.read_bytes()
    bad = root/'invalid job.json'
    bad.write_text(json.dumps(dict(first['config'], prns=[33])), encoding='utf-8')
    for cmd in ('queue', 'run'):
        call(cmd, '--example', 'reference', '--prns', 'C04', fail=True)
        call(cmd, '--example', 'reference', '--if', 'oops', fail=True)
        call(cmd, '--config', bad, fail=True)
    for cmd in ('cancel', 'first', 'delete'):
        call(cmd, 'not-an-id', fail=True)
    require(db.read_bytes() == before, 'invalid receiver arguments triggered recovery or drained the queue')
    require(json.loads(call('jobs'))[-1]['phase'] == 'Interrupted', 'stale worker at restart')
    run = json.loads(call('batch'))
    summary = run['summary']
    require(run['id'] == 3 and run['phase'] == 'Complete' and summary['samples'] == summary['total'], run)
    require(call('batch') == b'', 'empty queue')
    call('cancel', 3, fail=True)
    call('first', 3, fail=True)
    # Only a controller may perform startup recovery. Independent reads of
    # a completed job must also leave unrelated interrupted work untouched.
    with db_session(db) as conn:
        conn.execute("update jobs set phase='Running' where id=1")
        conn.execute("update jobs set phase='Importing' where id=2")
    before = db.read_bytes()
    call('verify', 3)
    call('replay', 3, 0)
    call('incidents', 3)
    call('export', 3, 'solutions', root/'inspect.csv')
    call('render', root/'inspect.png', 3, 'overview', 540, 520, 'en', 'dark')
    call('render', root/'missing.png', 3, 'overview', 540, 520, 'en', 'dark', 'C01', fail=True)
    call('compare', '1,3', '-', fail=True)
    call('plot', 3, 'cn0', root/'missing.json', '--prn', 'C01', fail=True)
    require(db.read_bytes() == before, 'inspecting a run changed an unrelated job')
    require([r['phase'] for r in json.loads(call('jobs'))] == ['Complete', 'Interrupted', 'Interrupted'],
            'controller failed to recover stale jobs')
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
            require(m['rms_dbfs'] == epoch['rms_dbfs'], 'indexed input level')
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
        interrupted_writes(call, db, third, index, payload, marks)
    call('verify', 3)
    if not recording:
        # Exercise an entry ending at either side of the chunk boundary,
        # exactly on it, and after multiple reads. JSON whitespace is valid.
        head, entry, rest = index.split(b'\n', 2)
        for length in (262143, 262144, 262145, 1048577, 1048578):
            padded = head + b'\n' + entry.ljust(length-1, b' ') + b'\n' + rest
            (archive/'index').write_bytes(padded)
            with db_session(db) as conn:
                conn.execute('update jobs set result=? where id=3', (json.dumps(dict(summary, index_crc=zlib.crc32(padded))),))
            invalid = length > 1048577
            call('verify', 3, fail=invalid)
            call('replay', 3, 0, fail=invalid)
            output = root / f'boundary-{length}.jsonl'
            call('export', 3, 'jsonl', output, fail=invalid)
            require(output.exists() != invalid, 'invalid index published')
            if not invalid:
                require(output.read_bytes() == call('replay', 3), 'streaming and random access disagree')
                output.unlink()
        # An otherwise valid last line can fail the whole-index checksum.
        # No data already streamed to the temporary file may be published.
        (archive/'index').write_bytes(index[:-1] + b' \n')
        late = root/'late.jsonl'
        call('export', 3, 'jsonl', late, fail=True)
        require(not late.exists(), 'late checksum failure published')
        # Recreate both historical index shapes in our generated sandbox.
        for extended in (False, True):
            extra = {'traces', 'raw', 'smoothed', 'filtered', 'selected', 'pdop', 'sky', 'rms_dbfs', 'activity'}
            if not extended:
                extra.update(('gps', 'scans', 'stamps'))
            rows = [index.splitlines()[0].replace(b'"version":2', b'"version":1', 1)]
            rows.extend(json.dumps({k: v for k, v in m.items() if k not in extra}, separators=(',', ':')).encode() for m in marks)
            legacy = b'\n'.join(rows)+b'\n'
            (archive/'index').write_bytes(legacy)
            with db_session(db) as conn:
                conn.execute('update jobs set result=? where id=3', (json.dumps(dict(summary, index_crc=zlib.crc32(legacy))),))
            call('verify', 3)
            require((archive/'index').read_bytes() == legacy, 'read-only index compatibility')
            for activity in (None, dict(marks[0]['activity'], locked=1 << 9)):
                bad = json.dumps(dict(json.loads(rows[1]), activity=activity)).encode()
                invalid = b'\n'.join([rows[0], bad, *rows[2:]]) + b'\n'
                (archive/'index').write_bytes(invalid)
                with db_session(db) as conn:
                    conn.execute('update jobs set result=? where id=3', (json.dumps(dict(summary, index_crc=zlib.crc32(invalid))),))
                call('verify', 3, fail=True)
        (archive/'index').write_bytes(index)
        with db_session(db) as conn:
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
        cm = cm_telemetry(payload, marks, kind) if kind in ('observations', 'symbols') and run['config']['family'] == 'L2C' else None
        for row in reader:
            require(None not in row and None not in row.values() and row['run_id'] == '3', (kind, row))
            require(float(row['elapsed_s']) == int(row['sample']) / run['config']['rate'], (kind, row))
            if cm is not None:
                for field, value in next(cm).items():
                    got = float(row[field]) if row[field] else None
                    require(got == value, (kind, rows, field, value, got))
            if kind == 'observations':
                used += row['used'] == 'true'
                ranges += bool(row['pseudorange_m'])
                require(row['used'] != 'true' or row['range_status'] == 'Available', row)
            rows += 1
        if cm is not None:
            require(next(cm, None) is None, (kind, 'missing CM export'))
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
    with db_session(other) as conn:
        conn.execute('create table analysis_runs(id integer primary key)')
    before = other.read_bytes()
    call('jobs', fail=True, library=other)
    require(before == other.read_bytes(), 'foreign database changed')
    call('run', 'L1CA', root/'missing.iq', fail=True)
    require(json.loads(call('jobs'))[0]['phase'] == 'Failed' and json.loads(call('jobs'))[1] == run, 'immutable completed run')
    if not recording:
        deletion(call, root, db, run, archive, index, payload)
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
