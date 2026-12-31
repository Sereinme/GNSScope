#!/usr/bin/env python3
"""Check a Blood executable's queue, moved archives, replay, CSVs and satellite selections.

Use `generated` for public IQ checks on all five families. For `all` or
named recordings use a blood_qa.py JSONL baseline from the same platform.
Only temporary libraries owned by this check are moved or removed.
"""

import argparse
from collections import Counter
from contextlib import ExitStack
import csv
from dataclasses import replace
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zlib

from blood_history_qa import check_activity, check_cm_views
from blood_iq import generated
from blood_qa import CASES, DATA, ROOT, db_session, require


COMPONENT = dict(Ca='GPS-L1CA', Cd='GPS-L1CD', Cp='GPS-L1CP', Cm='GPS-L2CM', Cl='GPS-L2CL',
                 I5='GPS-L5I', Q5='GPS-L5Q', D1='BDS-B1I-D1', D2='BDS-B1I-D2')
TABLES = ('solutions', 'observations', 'events', 'frames', 'symbols', 'acquisition')


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def snapshot(folder):
    return {p.relative_to(folder): digest(p) for p in folder.rglob('*') if p.is_file() and p.suffix != '.lock'}


def check_generated(case, stream):
    """Check the transmitted components, clocks and bits before trusting the replay baseline."""
    family = case.family
    acquired = {'L1CA': {'Ca': 4}, 'L1C': {'Cd': 4, 'Cp': 4}, 'L2C': {'Cm': 3},
                'L5': {'Q5': 3}, 'B1I': {'D2': 4, 'D1': 7}}[family]
    locked = {**acquired, **{'L2C': {'Cl': 3}, 'L5': {'I5': 3}}.get(family, {})}
    epochs = list(map(json.loads, stream.splitlines()))
    end = epochs[-1]
    total = Path(case.path).stat().st_size//2
    stride = case.rate//1000 * (200 if family in ('L1CA', 'L1C') else 40)
    require([e['sample'] for e in epochs] == [*range(stride, total, stride), total], (family, 'file clock'))
    require(end['locks'] == len(set(locked.values())), (family, 'satellite count'))
    if family != 'L1CA':
        require(end['iq']['samples'] == 1 and not end['symbols'] and not end['spectrum'] and
                end['rows'] == epochs[-2]['rows'], (family, 'one-sample tail'))
    else:
        require(end['pvt_due'] is False and end['sample'] == 2013 * 2046, 'C/A diagnostic tail')
    prns = list(map(int, case.prns.split(',')))
    peaks = [p for e in epochs for p in e['peaks']]
    require({p['key']['prn'] for p in peaks} == set(prns), (family, 'absent PRN was never searched'))
    require(Counter((p['key']['part'], p['key']['prn']) for p in peaks if p['detected']) ==
            Counter(acquired.items()), (family, 'wrong acquisition'))
    require(all(p['frequency'] == p['lag'] == 0 for p in peaks if p['detected']), (family, 'peak'))
    events = [m for e in epochs for m in e['events']]
    require(Counter((m['kind'], m['key']['part'], m['key']['prn']) for m in events) ==
            Counter((kind, part, prn) for part, prn in acquired.items() for kind in ('Acquired', 'Locked')),
            (family, 'unexpected segment or event'))
    for epoch in epochs:
        require(epoch['total'] == total and [r['prn'] for r in epoch['rows']] == prns and not epoch['frames'] and
                not epoch['ranges'] and not epoch['candidates']['selected'] and
                all(r['range'] is None and not r['used'] for r in epoch['rows']), (family, 'spurious navigation'))
    seen = set()
    for row in end['rows']:
        for channel in (row['data'], row['pilot']):
            if not channel:
                continue
            part = channel['key']['part']
            v = channel['reading']
            if row['prn'] != locked.get(part):
                require(channel['state'] == 'Search' and v is None, (family, 'false lock', channel['key']))
                continue
            require(channel['key']['prn'] == row['prn'] and channel['state'] == 'Locked' and channel['segment'] == 1
                    and v and abs(v['hz']) < .05 and v['end'] <= total, (family, 'tracking', part))
            phase = {'Cp': 139, 'Cl': 11, 'Q5': 8, 'I5': 0, 'D1': 19}.get(part)
            require(v['secondary'] == phase, (family, 'secondary phase', part, v['secondary']))
            if part in acquired:
                profile = [math.hypot(z['i'], z['q']) for z in channel['profile']]
                require(len(profile) == (7 if part == 'Q5' else 21) and max(profile) > 0 and
                        all(map(math.isfinite, profile)), (family, 'missing measured profile', part))
            seen.add(part)
    require(seen == set(locked), (family, 'missing channel', seen))

    symbols = [s for e in epochs for s in e['symbols']]
    # For an unframed Costas loop only changes of sign are unambiguous.
    if family in ('L1C', 'L2C', 'L5'):
        part, start, step, count = {'L1C': ('Cd', 60, 10, 134), 'L2C': ('Cm', 0, 20, 12),
                                    'L5': ('I5', 3, 10, 21)}[family]
        require(len(symbols) == count, (family, 'symbol count', len(symbols)))
        for i, symbol in enumerate(symbols):
            same = i % (2 if family == 'L2C' else 3) == 0
            require(symbol['segment'] == 1 and symbol['key'] == dict(part=part, prn=locked[part]) and
                    abs(symbol['origin'] - (start + step*i)*(case.rate//1000)) < 0.1 and
                    symbol['soft'] * symbols[0]['soft'] * (1 if same else -1) > 0, (family, 'symbol', i))
    else:
        require(not symbols, (family, 'spurious symbols'))
    return dict(sha256=hashlib.sha256(stream).hexdigest(), epochs=len(epochs), frames=0, fixes=0, ranges=0,
                symbols=len(symbols), first_fix_s=None, events=Counter(e['kind'] for e in events))


def pack_cm(packed, data, rate):
    require(len(data) % 8 == 0, 'incomplete LS4 word')
    words = bytearray(len(data))
    for i in range(8):
        words[i::8] = data[7-i::8]
    packed.write_bytes(words)
    packed.with_suffix('.ini').write_text('#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\n'
        f'SFT=16\nSMP_OFFSET=0\nBW_DIV_A=1\nSMP={rate}\n[channel A]\nCFA=1227600000\nBUF_SIZE_A=1\n')


def check_cm_reads(call, case, root):
    """Compare streaming integrals with the full-IQ profile path across partial LS4 words."""
    # Insert one sample per ms so that 17 ms reads start on all four IQ
    # positions in a packed word. Keep a four-sample, nonzero publication tail.
    source = Path(case.path).read_bytes()[:-2]
    stride = 2 * (case.rate // 1000)
    data = b''.join(source[i:i+stride] + source[i+stride-2:i+stride] for i in range(0, len(source), stride))
    data += bytes.fromhex('807f 00ff 0102 ff80')
    rate = case.rate + 1000
    iq = root/'CM.dat'
    iq.write_bytes(data)
    packed = root/'packed.LS4'
    pack_cm(packed, data, rate)
    wide = root/'CM16.dat'
    # Scale signed IQ by 256 and include both 16-bit rails in the short tail.
    padded = bytearray(len(data)*2)
    padded[1::2] = data
    padded[-16:-12] = struct.pack('<hh', -32768, 32767)
    wide.write_bytes(padded)
    expected = None
    for path, layout in ((iq, 'iq8'), (packed, 'ls4'), (wide, 'iq16')):
        args = ['--jsonl', 'L2C', path, '--rate', rate, '--layout', layout, '--prns', case.prns,
                '--interval-ms', 80, '--width', 100]
        stream = call(*args, '--chunk-ms', 17)
        require(stream == call(*args, '--serial', '--chunk-ms', 59, threads=1), (layout, 'CM block overlap'))
        if layout == 'iq8':
            expected = stream
        if layout == 'ls4':
            require(stream == expected, 'packed CM file clock or samples changed')
        reference = list(map(json.loads, call(*args, '--profile', '--chunk-ms', 37).splitlines()))
        require(reference[-1]['locks'] == 1 and reference[-1]['iq']['samples'] == 4 and
                reference[-1]['rows'][0]['data']['profile'], (layout, 'CM reference lock or tail'))
        for epoch in reference:
            for row in epoch['rows']:
                row['data'].update(profile=[], profile_step=0)
        require(list(map(json.loads, stream.splitlines())) == reference, (layout, 'CM integral differs from IQ'))


def check_cm_preview(call, case, root):
    """A two-period burst can seed a CM trial but cannot confirm a recovery."""
    source = Path(case.path).read_bytes()[:163680]
    # Stretch the first G03 symbol from four to ten samples per slot.
    symbol = b''.join(source[i:i+2]*10 for i in range(0, len(source), 8))
    period = 204_600
    require(len(symbol) == 2*period, 'CM signal period')
    db = root/'CM preview.sqlite3'
    args = ['--preview', '--prns', 'G03', '--width', 100, '--retry-ms', 40, '--no-grid']

    def views(n, rows):
        readings = [(e['sample'], e['rows'][0]['data']['reading']['lock'] if e['locks'] else None) for e in rows]
        check_cm_views(lambda cmd, *opts: call('--'+cmd, *opts), db, n, root, readings, rune=False)

    for case_id, (mask, tail) in enumerate([
            ('111110000011111111', ['Search', 'Search', 'Acquired', 'Recovered']),
            ('111110001100011111', ['Search', 'Acquired', 'Rejected', 'Search', 'Acquired', 'Recovered']),
            ('111110000011', ['Search', 'Search', 'Acquired'])], 1):
        file = root/f'CM preview {case_id}.dat'
        packed = root/f'packed preview {case_id}.LS4'
        data = b''.join(symbol if bit == '1' else bytes(2*period) for bit in mask)
        file.write_bytes(data)
        pack_cm(packed, data, 10_230_000)
        raw = call('--jsonl', 'L2C', file, *args, '--chunk-ms', 17)
        require(raw == call('--jsonl', 'L2C', packed, *args, '--serial', '--chunk-ms', 59, threads=1), 'CM trial timing')
        rows = list(map(json.loads, raw.splitlines()))
        require(len(rows) == len(mask) and all(e['sample'] == (i+1)*period and len(e['rows']) == 1 and
                not (e['pvt_due'] or e['frames'] or e['symbols'] or e['ranges'] or e['candidates']['selected'] or
                     e['rows'][0]['pilot']) for i, e in enumerate(rows)), 'unexpected CM clock or navigation')
        events = [a for row in rows for a in row['events']]
        require([a['kind'] for a in events] == ['Acquired', 'Locked', 'Loss', *tail], events)
        for row in rows:
            for event in row['events']:
                is_search = event['kind'] == 'Search'
                require(event['sample'] < event['decision'] == row['sample'] and
                        event['delay'] == (None if is_search else event['sample'] % period) and
                        (event['ratio'] is None) == is_search, 'CM origin and decision clocks')
                if event['kind'] == 'Recovered':
                    require(row['locks'] == 1 and event['segment'] == 2, 'CM lock confirmation')
        run = json.loads(call('--run', db, 'L2C', file, *args))
        n = run['id']
        require(n == case_id and run['config']['interval_ms'] == 20 and call('--replay', db, n) == raw, 'CM replay')
        issues = [x['event'] for x in map(json.loads, call('--incidents', db, n, '--evidence').splitlines())]
        require([v['kind'] for v in issues if v['incident'] == 'Restored'] ==
                (['Recovered'] if 'Recovered' in tail else []), 'CM false restoration')
        require(sum(v['incident'] == 'Detected' for v in issues) == tail.count('Acquired'), 'missing CM candidate')
        views(n, rows)
        path = root/f'cm-{n}.csv'
        call('--export', db, n, 'observations', path)
        with path.open() as f:
            for row, epoch in zip(csv.DictReader(f), rows, strict=True):
                reading = epoch['rows'][0]['data']['reading']
                require(row['signal'] == 'GPS-L2CM' and row['pvt_due'] == 'false' and not row['pseudorange_m'] and
                        (float(row['ratio']) == reading['power'] if reading else not row['ratio']), 'CM diagnostic export')

    # A native search publishes its clock even if it never finds a peak.
    quiet = root/'no signal.dat'
    quiet.write_bytes(bytes(20*2*period))
    run = json.loads(call('--run', db, 'L2C', quiet, *args))
    rows = list(map(json.loads, call('--replay', db, run['id']).splitlines()))
    require(len(rows) == 20 and all(e['sample'] == (i+1)*period and e['rows'][0]['data']['state'] == 'Search'
            and not e['locks'] and not e['rows'][0]['data']['reading'] for i, e in enumerate(rows)), 'CM search clock')
    views(run['id'], rows)


def check_csv(run, epoch, tables):
    cfg = run['config']
    selected = epoch['candidates']['selected']
    fix = epoch['candidates'].get((selected or '').lower())
    bds = cfg['family'] == 'B1I'
    signal = 'BDS-B1I' if bds else 'GPS-' + cfg['family'].upper()
    policy = {'Strict': 'strict', 'Research': 'research', 'L1Reference': 'l1_reference'}[cfg['policy']]

    def read(name):
        row = next(tables[name], None)
        require(row is not None and None not in row and None not in row.values(), (name, 'missing or misaligned row'))
        require(int(row['run_id']) == run['id'] and row['signal'] == signal and
                int(row['sample']) == epoch['sample'] and float(row['elapsed_s']) == epoch['sample']/cfg['rate'] and
                row['l5_health_policy'] == (policy if cfg['family'] == 'L5' else '') and
                row['pvt_due'] == str(epoch['pvt_due'] is not False).lower() and
                row['research_only'] == str(epoch['research_only']).lower(), (name, 'CSV identity', signal, epoch['sample']))
        return row

    def fields(row, **expected):
        for name, value in expected.items():
            cell = row[name]
            if isinstance(value, float):
                ok = bool(cell) and float(cell) == value
            elif isinstance(value, bool):
                ok = cell == str(value).lower()
            else:
                ok = cell == ('' if value is None else str(value))
            require(ok, (signal, epoch['sample'], name, value, cell))

    def satellite(prn):
        return ('C' if bds else 'G') + f'{prn:02}'

    solution = read('solutions')
    fields(solution, selected=selected, locked=epoch['locks'], available=epoch['ranges'],
           used=fix['count'] if fix else 0, receiver_sow=epoch['receiver_tow'], week_conflict=epoch['week_conflict'])
    for clock in ('system', 'gps'):
        time = epoch[clock] or {}
        fields(solution, **{clock+'_week': time.get('week'), clock+'_sow': time.get('tow')})
    for prefix in ('', 'raw', 'smoothed', 'kalman'):
        candidate = epoch['candidates'][prefix] if prefix else fix
        for axis in 'xyz':
            label = (prefix+'_' if prefix else '') + axis + '_m'
            fields(solution, **{label: candidate['ecef'][axis] if candidate else None})
    for channel in epoch['rows']:
        row = read('observations')
        pilot = channel['pilot'] or {}
        fields(row, satellite=satellite(channel['prn']), range_status=channel['status'], used=channel['used'],
               component=COMPONENT[channel['source']] if channel['source'] else None, frames=channel['frames'],
               data_state=channel['data']['state'], data_segment=channel['data']['segment'],
               pilot_state=pilot.get('state'), pilot_segment=pilot.get('segment'), healthy=channel['health'],
               l5_healthy=channel['health'] if cfg['family'] == 'L5' else None, l1_healthy=channel['l1_healthy'],
               pseudorange_m=channel['range'], residual_m=channel['residual'], sigma_m=channel['sigma'],
               velocity_residual_mps=channel['velocity_residual'], range_shift_ms=channel.get('range_shift_ms'))
        for part in ('data', 'pilot'):
            profile = (channel[part] or {}).get('profile', [])
            values = row[part+'_profile']
            actual = [tuple(map(float, point.split(':'))) for point in values.split(';')] if values else []
            require(actual == [(z['i'], z['q']) for z in profile], ('profile', signal, part, epoch['sample']))

    for table in ('events', 'frames', 'symbols', 'acquisition'):
        for item in epoch['peaks' if table == 'acquisition' else table]:
            row = read(table)
            key = item['key']
            fields(row, satellite=satellite(key['prn']) if key else None, component=COMPONENT[key['part']] if key else None)
            if table != 'acquisition':
                fields(row, segment=item['segment'])
            if table == 'events':
                fields(row, event_sample=item['sample'], kind=item['kind'], message_id=(item['message'] or {}).get('id'),
                       decision_sample_exclusive=item.get('decision'), doppler_hz=item['frequency'], detail=item.get('detail'))
            elif table == 'frames':
                msg = item['message']
                fields(row, start_sample=item['origin'], decision_sample_exclusive=item['end'], bits=item['bits'],
                       message_id=msg['id'], week=msg['week'], tow=msg['anchor']['tow'], corrected=msg['corrected'],
                       inverted=msg['inverted'], healthy=msg['healthy'], l1_healthy=msg['l1_healthy'])
            elif table == 'symbols':
                fields(row, start_sample=item['origin'], index=item['index'], soft=item['soft'])
                if item.get('cm'):
                    cm = item['cm']
                    fields(row, cn0_dbhz=cm['cn0'], doppler_hz=cm['hz'], ratio=cm['ratio'],
                           cl_phase=(cm['cl'] or {}).get('phase'), cl_cycles=(cm['cl'] or {}).get('cycles'))
            else:
                fields(row, start_sample=item['sample'], period_samples=item['period'], lag_samples=item['lag'],
                       doppler_hz=item['frequency'], refined_hz=item['refined'], peak_to_mean=item['ratio'],
                       detected=item['detected'], guided=item['guided'], secondary=item['secondary'])


def check_run(call, db, run, key, case, expected, ordinal):
    n, summary = run['id'], run['summary']
    require(run['phase'] == 'Complete' and summary['samples'] == summary['total'], (key, 'incomplete run'))
    for field in ('epochs', 'frames', 'fixes', 'ranges'):
        require(summary[field] == expected[field], (key, field, summary[field], expected[field]))
    first = summary['first']/case.rate if summary['first'] is not None else None
    require(first == expected['first_fix_s'], (key, 'first fix', first))
    require(call('--verify', db, n).strip() == f"Verified {summary['epochs']} epochs".encode(), (key, 'verification'))
    folder = Path(f'{db}.run-{n}')
    index = folder/'index'
    require(zlib.crc32(index.read_bytes()) == summary['index_crc'], (key, 'index checksum'))
    output = db.parent.parent/f'{key}.jsonl'
    call('--export', db, n, 'jsonl', output)
    require(digest(output) == expected['sha256'], (key, 'JSONL export'))
    output.unlink()
    paths = {name: db.parent.parent/f'{key} {name}.csv' for name in TABLES}
    for name, path in paths.items():
        call('--export', db, n, name, path)
    stream = hashlib.sha256()
    events = Counter()
    symbols = rows = count = peaks = used = 0
    seeks = {}
    with index.open('rb') as marks, (folder/'records').open('rb') as records, ExitStack() as stack:
        header = json.loads(next(marks))
        require(header['version'] == 2 and all(header[k] == run[k] for k in ('config', 'id', 'started')), (key, 'binding'))
        tables = {name: csv.DictReader(stack.enter_context(p.open(encoding='utf-8', newline=''))) for name, p in paths.items()}
        for name, reader in tables.items():
            fields = reader.fieldnames
            require(fields and len(fields) == len(set(fields)) and fields[:3] == ['run_id', 'signal', 'sample'], (key, name))
        for count, line in enumerate(marks, 1):
            mark = json.loads(line)
            require(records.tell() == mark['offset'], (key, 'offset', count))
            block = records.read(mark['size'])
            require(len(block) == mark['size'] and zlib.crc32(block) == mark['crc'], (key, 'record CRC', count))
            raw = zlib.decompress(block)
            epoch = json.loads(raw)
            require(len(raw) == mark['plain'] and epoch['sample'] == mark['sample'], (key, 'mark', count))
            stream.update(raw + b'\n')
            symbols += len(epoch['symbols'])
            peaks += len(epoch['peaks'])
            used += sum(row['used'] for row in epoch['rows'])
            events.update(e['kind'] for e in epoch['events'])
            rows += len(epoch['rows'])
            check_activity(mark['activity'], epoch)
            check_csv(run, epoch, tables)
            if count in (1, summary['epochs']//2, summary['epochs']):
                seeks[epoch['sample']] = raw + b'\n'
        require(count == summary['epochs'] and not records.read(1) and records.tell() == summary['bytes'], (key, 'tail'))
        require(used == summary['used'], (key, 'used count', used))
        for name, reader in tables.items():
            require(next(reader, None) is None, (key, 'extra CSV rows', name))
    require(stream.hexdigest() == expected['sha256'] and symbols == expected['symbols'] and events == expected['events'],
            (key, 'receiver output changed', stream.hexdigest()))
    for sample, raw in seeks.items():
        require(call('--replay', db, n, sample) == raw, (key, 'seek', sample))
    require(call('--replay', db, n, hash_output=True) == stream.digest(), (key, 'full replay'))
    # Exercise both forms of the same identifier at the same cursor. A
    # renderer silently falling back to its default satellite can look valid.
    page = ('overview', 'position', 'navigation', 'tracking', 'observations', 'compare')[ordinal % 6]
    width, height = (540, 520) if ordinal % 3 == 1 else (1568, 900)
    args = (n, page, width, height, 'zh' if ordinal % 2 else 'en', 'dark' if ordinal % 4 < 2 else 'light')
    prn = json.loads(next(iter(seeks.values())))['rows'][-1]['prn']
    sv = ('C' if case.family == 'B1I' else 'G') + f'{prn:02}'
    images = [db.parent.parent/f'{key} {value}.png' for value in (sv, prn)]
    for picture, value in zip(images, (sv, prn), strict=True):
        call('--render', db, picture, *args, value)
    pixels = images[0].read_bytes()
    require(pixels.startswith(b'\x89PNG') and struct.unpack('>2I', pixels[16:24]) == (width, height) and
            images[1].read_bytes() == pixels, (key, 'satellite selection', sv))
    for path in paths.values():
        path.unlink()
    return dict(case=key, sha256=stream.hexdigest(), epochs=count, observations=rows, symbols=symbols, seeks=len(seeks),
                frames=summary['frames'], events=events.total(), peaks=peaks, fixes=summary['fixes'], ranges=summary['ranges'], used=used,
                records=summary['bytes'], page=page, satellite=sv, image_sha256=digest(images[0]))


def group(call, cases, offset, baseline):
    # Keep this group for diagnosis if any step fails. Successful runs leave
    # only the machine-readable rows emitted by the caller.
    root = Path(tempfile.mkdtemp(dir=ROOT/'target/qa', prefix='blood-roundtrip-'))
    stage = root/'初次保存'
    stage.mkdir()
    db = stage/'批处理 #1.sqlite3'
    for i, (key, case) in enumerate(cases.items(), 1):
        if case.prns != '*':
            prefix = 'c' if case.family == 'B1I' else 'G'
            case = replace(case, prns=','.join(f'{prefix}{int(p):02}' for p in case.prns.split(',')))
        queued = json.loads(call('--queue', db, *case.args()[1:]))
        require(queued['phase'] == 'Queued' and queued['id'] == i, (key, 'queue identity'))
    runs = list(map(json.loads, call('--batch', db).splitlines()))
    require([j['id'] for j in runs] == list(range(1, len(cases)+1)) and not call('--batch', db), 'queue order')
    before = snapshot(stage)
    moved = stage.rename(root/'归档复查 #2')
    db = moved/db.name
    require(sorted(json.loads(call('--jobs', db)), key=lambda j: j['id']) == runs, 'moved library')
    checks = [check_run(call, db, run, key, cases[key], baseline[key], offset+i)
              for i, (key, run) in enumerate(zip(cases, runs, strict=True))]
    with db_session(db.as_uri()+'?mode=ro', uri=True) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'SQLite integrity')
        require(conn.execute('select count(*) from preferences').fetchone() == (0,), 'unexpected preferences')
    require(snapshot(moved) == before, 'replay modified the library or an archive')
    shutil.rmtree(root)
    return checks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cases', nargs='+', choices=[*CASES, 'all', 'generated'])
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--baseline', type=Path, help='Recorded IQ results, defaults to docs/blood/results/receiver.jsonl')
    parser.add_argument('--plan', action='store_true')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if 'generated' in args.cases and (args.cases != ['generated'] or args.baseline):
        parser.error('Run generated by itself. It measures its own baseline.')
    env = dict(os.environ, BLOOD_THREADS='4', PYTHONUTF8='1')
    env.pop('GNSSCOPE_RINEX_NAV', None)
    env.pop('GNSSCOPE_BLOOD_LIBRARY', None)

    def call(*cmd, hash_output=False, threads=4):
        argv = [binary, *map(str, cmd)]
        if not hash_output:
            return subprocess.check_output(argv, env=dict(env, BLOOD_THREADS=str(threads)), timeout=600)
        with subprocess.Popen(argv, stdout=subprocess.PIPE, env=env) as replay:
            try:
                result = hashlib.file_digest(replay.stdout, 'sha256').digest()
                require(replay.wait(timeout=30) == 0, ('replay failed', cmd))
            except BaseException:
                replay.kill()
                raise
        return result

    qa = ROOT/'target/qa'
    if args.cases == ['generated']:
        if args.plan:
            for f in ('docs/blood/results/components.json', 'crates/gnss-data/src/prn_codes.inl'):
                require((ROOT/f).is_file(), f)
            print('generated ready')
            return
        qa.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory(dir=qa, prefix='blood-iq-') as tmp:
            cases = generated(Path(tmp), call('--component-codes'))
            check_cm_reads(call, cases['L2C'], Path(tmp))
            check_cm_preview(call, cases['L2C'], Path(tmp))
            baseline = {}
            for key, case in cases.items():
                raw = call(*case.args())
                baseline[key] = check_generated(case, raw)
                for mode, size in [('--serial', 37), ('--serial-search', 17), ('--serial-track', 59)]:
                    other = call(*case.args(), mode, '--chunk-ms', size, threads=1 if mode == '--serial' else 4)
                    require(raw == other, (key, mode, size, 'nondeterministic output'))
            for row in group(call, cases, 0, baseline):
                print(json.dumps(dict(**row, modes=4)), flush=True)
        return

    source = args.baseline or ROOT/'docs/blood/results/receiver.jsonl'
    baseline = {r['case']: r for r in map(json.loads, source.read_bytes().splitlines())}
    keys = list(CASES) if 'all' in args.cases else list(dict.fromkeys(args.cases))
    for key in keys:
        iq = DATA/CASES[key].path
        require(key in baseline and iq.is_file(), (key, 'missing baseline or recording'))
        if iq.suffix == '.LS4':
            require(iq.with_suffix('.ini').is_file(), (key, 'missing INI'))
        if args.plan:
            print(key, 'ready')
    if args.plan:
        return
    qa.mkdir(exist_ok=True, parents=True)
    images = set()
    for offset in range(0, len(keys), 3):
        for row in group(call, {k: CASES[k] for k in keys[offset:offset+3]}, offset, baseline):
            require(row['image_sha256'] not in images, (row['case'], 'duplicate image'))
            images.add(row['image_sha256'])
            print(json.dumps(row), flush=True)


if __name__ == '__main__':
    main()
