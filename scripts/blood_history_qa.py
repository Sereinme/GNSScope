#!/usr/bin/env python3
"""Validate the read-only Rune reader and independent Blood replay copies."""

import argparse
import base64
from collections import Counter
import csv
import hashlib
import itertools
import json
import math
import os
from pathlib import Path, PureWindowsPath
import struct
import subprocess
import tempfile
import zlib

from blood_qa import ROOT, db_session, require


def compact(value):
    return json.dumps(value, separators=(',', ':'), ensure_ascii=False)


def checksum(data):
    value = 0
    for byte in data:
        value ^= byte << 56
        for _ in range(8):
            value = ((value << 1) ^ (0x42F0E1EBA9EA3693 if value >> 63 else 0)) & 0xFFFFFFFFFFFFFFFF
    return value


def stream(path, version, nonce, rate, step, rows):
    """Write the three original segment formats independently of the Blood reader."""
    path.mkdir()
    offset = bytearray()
    records = bytearray()
    span = 3 * rate
    for i, group in itertools.groupby(rows, key=lambda x: (x[0] - 1) // span):
        before = len(records)
        group = list(group)
        for t, raw in group:
            records.extend(struct.pack('<2Q', t, len(raw)) + raw)
        if version == 1:
            offset.extend(struct.pack('<Q', len(records)))
        else:
            item = struct.pack('<5Q', before, len(records), group[0][0], group[-1][0], checksum(records[before:]))
            tag = checksum(struct.pack('<3Q', nonce, span, i) + item)
            offset.extend(item + struct.pack('<Q', tag))
    seal = struct.pack('<8s3Q', f'GNSL5V0{version}'.encode(), span, rows[-1][0], len(records))
    if version > 1:
        seal += struct.pack('<Q', nonce)
    if version > 2:
        seal += struct.pack('<2Q', step, rate)
    digest = checksum(seal)
    (path/'complete').write_bytes(seal if version == 1 else seal + struct.pack('<Q', digest))
    (path/'offsets').write_bytes(offset)
    (path/'records').write_bytes(records)
    return digest


def source_schema(db, settings=True):
    with db_session(db) as c:
        c.execute('CREATE TABLE analysis_runs(id INTEGER PRIMARY KEY, source TEXT, outcome TEXT, '
                  'started_at INTEGER, samples INTEGER, snapshot TEXT' + (',settings TEXT' if settings else '') + ')')
        c.execute('CREATE TABLE pending_jobs(id INTEGER PRIMARY KEY, input TEXT)')
        c.execute("INSERT INTO pending_jobs VALUES(4,'never-run.iq')")
        if settings:
            c.execute('CREATE TABLE l5_run_archives(run_id INTEGER PRIMARY KEY,archive_id TEXT UNIQUE,'
                      'seals TEXT,source TEXT,settings TEXT,started_at INTEGER)')


def l5_source(db, version, levels=None):
    source_schema(db)
    rate, period = (61_380_000, 140) if version == 3 else (30_690_000, 200)
    step = rate * period // 1000
    total = rate * 3 + 161
    cfg = compact(dict(signal='GPS-L5', sample_rate_hz=rate, pvt_output_rate_ms=period, has_cnav_search=True))
    src = compact(dict(File=dict(path='absent.iq', format='Int8')))
    with db_session(db) as c:
        for n in (1, 2):
            aid = 800100 + n
            rows, events = [], []
            for t in [*range(step, total, step), total]:
                state = 'rejected' if t == step and version == 3 else 'tracking'
                tail = dict(sample=t, processed_samples=t, status=state, channels=[])
                channels = ''
                if levels is not None:
                    # Match Rune's prepare_six_channels fixture. The event
                    # stream and the JSON stream are sealed independently.
                    index = min(len(rows), 2) if t < total else 3
                    level, event_level, event_hz = levels[index]
                    ch = dict(prn=3, segment=0, cm_locked=False, cl_locked=False, ephemeris=False,
                              frames=0, used=False, symbol_sample=str(t), doppler_hz='0',
                              pilot=dict(nh20=1, coherence='0.95', symbols=20, healthy=None))
                    if level != 'absent':
                        ch['cn0_dbhz'] = level
                    tail['channels'].append(ch)
                    channels = f'{t},channel,3,0,{t},1,{event_level},{event_hz},20,0,,false,,,\n'
                events.append((t, f'{t},epoch,{len(tail["channels"])},false\n{channels}'.encode()))
                rows.append((t, compact(tail).encode()))
            directory = Path(f'{db}.l5-{aid}')
            tags = [stream(directory, version, 64 + n, rate, step, events),
                    stream(directory/'epochs', version, 83 + n, rate, step, rows)]
            meta = dict(l5=True, archive_id=aid, sigma_column=True, epochs=[tail], rate_hz=rate, output_ms=period)
            if version > 1:
                meta['seals'] = tags
                c.execute('INSERT INTO l5_run_archives VALUES(?,?,?,?,?,?)', (n, str(aid), compact(tags), src, cfg, 10000+n))
            snap = compact(dict(samples=total, epochs=[], scans=0, l2c=meta))
            c.execute('INSERT INTO analysis_runs VALUES(?,?,?,?,?,?,?)', (n, src, 'Complete', 10000+n, total, snap, cfg))
    return len(rows)


def legacy(db):
    source_schema(db, False)
    grid = struct.pack('<4B5I8f', 1, 4, 1, 0, 0, 2, 2, 1, 0, -25, 25, 0, 200, 1, 2, 9, 4)
    grid = base64.urlsafe_b64encode(grid).rstrip(b'=').decode()
    sat = dict(prn=4, channel='Healthy', doppler=0, cn0=42.5)
    scan = dict(prn=4, at_ms=0, code_phase=0, doppler_hz=25, scans=3, detected=True, peak_ratio=3.7)
    pos = dict(kind='Raw', latitude_deg=0, longitude_deg=0, altitude_m=0, used=4, age_ms=0,
               ecef=[6378137, 0, 0], speed_mps=0, gps_week=2435, gps_time=18.0, gps_week_mod_1024=387,
               horizontal_sigma_m=1.23, vertical_sigma_m=4.56)
    epochs = []
    for i in range(7):
        info = dict(simulated=True, satellites=[dict(sat, prn=p) for p in (4, 5, 6, 7)])
        if i == 0:
            info.update(acquisitions=[scan], acq_grids=['?', grid, grid], events=['TRK G04 start', 'MORE "2", archived'])
        if i == 1:
            info['events'] = ['LOSS G04', 'TRK G04 start', 'LOSS G04', 'LOSS G07']
            info['satellites'][0]['channel'] = 'Tracking'
        if i == 2:
            info['events'] = ['LOSS G04']
        if i in (2, 3, 4):
            info.update(position=dict(pos, age_ms=(i % 2)*50, gps_time=18+(i//2)*0.1))
        if i in (3, 5):
            info['satellites'][2]['pseudorange'] = 23_400_123.5
        if i == 5:
            del info['satellites'][0]['doppler']
            del info['satellites'][1]['cn0']
        if i in (0, 2, 4, 6):
            info['pvt_age_ms'] = 0
        if i == 6:
            info['candidates'] = [dict(kind='Raw', status='Need 5 sats', selected=False, converged=False)]
        epochs.append(dict(start_sample=200_000*i, samples=4000, telemetry=info))
    snap = compact(dict(samples=0, scans=3, epochs=epochs))
    with db_session(db) as c:
        c.execute('INSERT INTO analysis_runs VALUES(1,?,\'Complete\',111,0,?)', ('"Demo"', snap))
        c.execute('INSERT INTO analysis_runs VALUES(2,?,\'Cancelled\',112,0,NULL)', ('"Demo"',))
        c.execute('INSERT INTO analysis_runs VALUES(3,?,\'Complete\',113,0,?)', ('"Demo"', snap.replace('"start_sample":200000', '"start_sample":0')))
    return epochs


def digest(db):
    paths = [db, *db.parent.glob(db.name+'-*'), *db.parent.glob(db.name+'.l5-*/**/*'),
             *db.parent.glob(db.name+'.run-*/*')]
    result = {}
    for p in paths:
        if p.is_file():
            h = hashlib.sha256()
            with p.open('rb') as f:
                for block in iter(lambda: f.read(1024 * 1024), b''):
                    h.update(block)
            result[p] = p.stat().st_mtime_ns, h.hexdigest()
    return result


def unchanged(db, before):
    after = digest(db)
    changed = [str(p) for p in before.keys() | after.keys() if before.get(p) != after.get(p)]
    require(not changed, ('input changed', changed))


def check_cm_views(call, db, run, root, readings, *, rune):
    """Check the actual replay controls and both exported labels against the source samples."""
    before = digest(db)
    pages = ['Overview'] if len(readings) >= 2 else []
    if pages and any(value is not None for _, value in readings):
        pages.append('Tracking')
    timings = json.loads(call('probe-ui', db, run, 6))
    require([row['page'] for row in timings] == pages and all(row['frames'] == 6 for row in timings),
            ('unexpected CM timing pages', timings))
    if not readings:
        unchanged(db, before)
        return
    titles = ('Coherence', '相干度') if rune else ('Squared coherence', '相干度平方')
    for lang, title in zip(('en', 'zh'), titles, strict=True):
        path = root/f'cm-lock-{run}-{lang}.json'
        call('plot', db, run, 'Lock', path, *(['--zh'] if lang == 'zh' else []))
        obj = json.loads(path.read_bytes())
        header = obj['metadata']
        axes = 'diagnostic-CmCoherence' if rune else 'diagnostic-CmSquaredCoherence'
        require(header['title'] == header['y_label'] == title and header['axes'] == axes and
                header['diagnostic']['plot'] == 'Lock', header)
        series, = obj['rows']
        for point, (sample, value) in zip(series, readings, strict=True):
            require(point['component'] == 'Cm' and point['sample'] == sample and point['y'] == value,
                    ('wrong CM measurement or gap', point, sample, value))
    unchanged(db, before)


def payload(path):
    with path.open('rb') as f:
        while head := f.read(16):
            sample, n = struct.unpack('<2Q', head)
            data = f.read(n)
            require(len(data) == n, 'truncated source')
            yield sample, data


def records(db, run):
    folder = Path(f'{db}.run-{run}')
    with (folder/'index').open('rb') as index, (folder/'records').open('rb') as archive:
        require(json.loads(next(index))['id'] == run, 'ID binding')
        for entry in index:
            m = json.loads(entry)
            require(m['offset'] == archive.tell(), 'offset')
            raw = archive.read(m['size'])
            require(zlib.crc32(raw) == m['crc'], 'checksum')
            epoch = json.loads(zlib.decompress(raw))
            require(epoch['sample'] == m['sample'], 'timeline')
            check_activity(m['activity'], epoch)
            yield epoch
        require(not archive.read(1), 'unreferenced bytes')


def check_activity(activity, epoch):
    masks = dict.fromkeys(('present', 'locked', 'weak', 'lost', 'symbols', 'decoded', 'ephemeris',
                           'assisted', 'cn0', 'doppler', 'ranging', 'used'), 0)
    masks['range_snapshot'] = epoch['pvt_due'] is not False or bool(epoch.get('unknown_age') or epoch['ranges'])
    for row in epoch['rows']:
        bit = 1 << row['prn']
        masks['present'] |= bit
        ch = row['data']
        pilot = row['pilot']
        if pilot and pilot['key']['part'] in ('Q5', row['source']):
            ch = pilot
        if ch['state'] in ('Lost', 'Weak', 'Locked'):
            masks[ch['state'].lower()] |= bit
        if ch['state'] != 'Locked':
            continue
        nav, orbit = row['recorded'] or {}, row['orbit'] or {}
        read = ch['reading'] or {}
        fields = read.get('reported') or {}
        flags = dict(symbols=row['symbols'] or nav.get('bit_sync') is not None or nav.get('soft') is not None,
                     decoded=row['message'] or (nav and row['data']['key']['part'] == 'Ca' and row['frames']),
                     ephemeris=(orbit and not orbit['rinex']) or nav.get('ephemeris') or nav.get('orbit_class'),
                     assisted=orbit.get('rinex'), cn0=read and fields.get('cn0', True),
                     doppler=row['doppler'] is not None or (read and not fields.get('missing_hz')),
                     ranging=row['range'] is not None or row.get('unaged_range') is not None, used=row['used'])
        for name, on in flags.items():
            if on:
                masks[name] |= bit
    require(masks == activity, ('indexed satellite activity', epoch['sample'], activity, masks))


def check_incidents(epochs, payloads):
    """Classify Rune messages from raw text and channel snapshots, without the Blood index."""
    rows = [json.loads(line) for line in payloads.splitlines()]
    last, pending, trial = {}, {}, set()
    expected = []
    for index, epoch in enumerate(epochs):
        t = epoch.get('telemetry') or {}
        locks = {}
        for slot, line in enumerate(t.get('events', [])):
            ordinal = len(expected)
            check = dict(incident='Other', before=None, after=None, attempt=None)
            expected.append(check)
            item = rows[ordinal]
            event = item['event']
            require(item['ordinal'] == ordinal and event['row'] == dict(epoch=index, slot=slot) and
                    item['stamp']['detail'] == line and event['sample'] == epoch['start_sample'], 'event identity')
            words = line.split()
            prn = next((int(x[1:]) for x in words if x.startswith('G') and x[1:].isdigit()), 0)
            kind = words[0]
            detail = words[2] if len(words) > 2 else ''
            if not 1 <= prn <= 32:
                if kind == 'LOSS':
                    check['incident'] = 'Unconfirmed'
                elif kind == 'REACQ':
                    check['incident'] = 'UnknownAttempt'
                continue
            require(event['prn'] == prn, 'event satellite')
            if kind == 'LOSS':
                prior = last.pop(prn, None)
                check.update(before=prior, incident='Confirmed' if prior is not None else 'Trial' if prn in trial else 'Unconfirmed')
                pending[prn] = check
                locks.pop(prn, None)
                trial.discard(prn)
            elif kind == 'REACQ' or (kind == 'TRK' and detail == 'start'):
                last.pop(prn, None)
                locks.pop(prn, None)
                if prn in pending and pending[prn]['attempt'] is None:
                    pending[prn]['attempt'] = ordinal
                if kind == 'TRK':
                    trial.add(prn)
                    check['incident'] = 'Started'
                else:
                    trial.discard(prn)
                    try:
                        finite = math.isfinite(float(detail))
                    except ValueError:
                        finite = False
                    check['incident'] = 'Searching' if detail == 'searching' else 'Detected' if finite else 'UnknownAttempt'
            elif kind == 'TRK' and detail in ('locked', 'recovered'):
                locks[prn] = check
                check['incident'] = 'Unverified'
            elif kind == 'TRK' and detail == 'weak':
                locks.pop(prn, None)
        trial.clear()
        for sat in t.get('satellites', []):
            prn = sat['prn']
            if sat['channel'] == 'Healthy':
                last[prn] = index
                loss = pending.pop(prn, None)
                if loss:
                    loss['after'] = index
                if prn in locks:
                    locks[prn]['incident'] = 'Restored' if loss and loss['incident'] == 'Confirmed' else 'Healthy'
            elif sat['channel'] != 'Suspect':
                last.pop(prn, None)
                if sat['channel'] == 'Tracking':
                    trial.add(prn)
    require(len(rows) == len(expected), 'unexpected event count')
    for row, check in zip(rows, expected):
        require(all(row['event'][k] == v for k, v in check.items()), (row, check))
    check_prior(epochs, rows)
    return Counter(x['incident'] for x in expected)


def check_prior(epochs, rows):
    """Independently reconstruct adjacent raw LOSS rows and channel data from Rune."""
    states = dict(Healthy='Locked', Suspect='Weak', Lost='Lost', Reacquiring='Reacquiring',
                  Tracking='Trial', Acquiring='Trial', Searching='Search')
    by_prn = {}
    for row in rows:
        event = row['event']
        if event['kind'] == 'Loss' and event['prn']:
            by_prn.setdefault(event['prn'], []).append(row)
        else:
            require('evidence' not in row, 'evidence attached to non-loss')
    for prn, losses in by_prn.items():
        for i, row in enumerate(losses):
            event = row['event']
            previous = losses[i-1]['event']['row'] if i else None
            following = losses[i+1]['event']['row'] if i+1 < len(losses) else None
            index = event['row']['epoch']
            end = following['epoch'] if following else len(epochs)
            through = end-1 if event['after'] is None and end > index else None
            prior = None
            if index:
                snapshot = epochs[index-1]
                t = snapshot.get('telemetry') or {}
                sat = next((s for s in t.get('satellites', []) if s['prn'] == prn), {})
                track = next((x for x in t.get('tracks', []) if x['prn'] == prn), {})
                state = sat.get('channel')
                prior = dict(epoch=index-1, sample=snapshot['start_sample'], state=states.get(state),
                             acquiring=state == 'Acquiring', cn0=sat.get('cn0'), doppler=sat.get('doppler'),
                             lock=track.get('pll_lock'), dll=track.get('dll_error'))
            expected = dict(row=event['row'], key=dict(part='Ca', prn=prn), sample=epochs[index]['start_sample'],
                            prior=prior, previous=previous, next=following, through=through)
            require(row.get('evidence') == expected, ('loss evidence', row.get('evidence'), expected))


class Checks:
    def __init__(self, root, binary, threads):
        self.root, self.binary = root, binary
        self.env = dict(os.environ, BLOOD_THREADS=str(threads))
        self.db = root/'独立副本.sqlite3'
        self.total = 0

    def call(self, command, *args, bad=False):
        p = subprocess.run([self.binary, '--'+command, *map(str, args)], env=self.env, capture_output=True, timeout=180)
        require(p.returncode == (2 if bad else 0), (command, args, p.returncode, p.stderr[:320]))
        self.total += 1
        return p.stderr if bad else p.stdout

    def copy(self, db, n, expected):
        audit = json.loads(self.call('rune-verify', db, n))
        for field, value in expected.items():
            require(audit[field] == value, (field, value, audit))
        run = json.loads(self.call('rune-import', db, n, self.db))
        summary = run['summary']
        info = summary['history']
        require(run['phase'] == 'Complete' and info['id'] == n and info['version'] == audit['version'], 'provenance')
        require(summary['samples'] == audit['last'] and summary['total'] >= summary['samples'], 'time origin')
        require(all(audit[k] == summary[k] for k in ('fixes','ranges','used','frames','epochs')), 'copy totals')
        require(info['simulated'] == audit['simulated'] and info['pvt_epochs'] == audit['pvt_epochs'], info)
        self.call('verify', self.db, run['id'])
        return run['id']

    def reject(self, source, n):
        before = self.call('jobs', self.db)
        folders = sorted(self.root.glob(self.db.name+'.run-*'))
        self.call('rune-verify', source, n, bad=True)
        self.call('rune-import', source, n, self.db, bad=True)
        dest = self.root/'incomplete.jsonl'
        self.call('rune-export', source, n, 'epochs', dest, bad=True)
        require(not dest.exists() and self.call('jobs', self.db) == before and
                folders == sorted(self.root.glob(self.db.name+'.run-*')), 'incomplete copy visible')

    def original(self, db, n):
        with db_session(db.resolve().as_uri()+'?mode=ro&immutable=1', uri=True) as c:
            doc = json.loads(c.execute('SELECT snapshot FROM analysis_runs WHERE id=?', (n,)).fetchone()[0])
        aid = doc['l2c']['archive_id']
        for table in ('epochs', 'events'):
            base = Path(f'{db}.l5-{aid}')
            src = (base/'epochs' if table == 'epochs' else base)/'records'
            dest = self.root/table
            self.call('rune-export', db, n, table, dest)
            self.call('rune-export', db, n, table, dest, bad=True)
            with dest.open('rb') as f:
                for _, data in payload(src):
                    require(f.read(len(data)) == data, 'original payload changed')
                    if table == 'epochs':
                        require(f.read(1) == b'\n', 'no JSONL delimiter')
                require(not f.read(1), 'unexpected data')
            dest.unlink()

    def grid_index(self, n):
        # Emulate a pre-bitmap V2 writer on independent copies. A null value
        # is different from an old writer which never emitted the field.
        for mode in ('missing', 'null', 'other', 'channels', 'both', 'null-channel', 'wrong-state', 'wrong-slot',
                     'activity', 'null-activity', 'wrong-activity'):
            db = self.root/f'grid-{mode}.sqlite3'
            with db_session(self.db) as src, db_session(db) as dest:
                src.backup(dest)
            src, out = Path(f'{self.db}.run-{n}'), Path(f'{db}.run-{n}')
            out.mkdir()
            (out/'records').write_bytes((src/'records').read_bytes())
            header, *lines = (src/'index').read_bytes().splitlines(keepends=True)
            marks = [json.loads(x) for x in lines]
            require(marks[0]['saved_grids'] == 1 << 4, 'grid bitmap')
            require(marks[0]['channels']['data']['locked'] == sum(1 << p for p in range(4, 8)), 'lock bitmap')
            for m in marks:
                if mode == 'null':
                    m['saved_grids'] = None
                elif mode in ('missing', 'other', 'both'):
                    del m['saved_grids']
                if mode in ('channels', 'both'):
                    del m['channels']
                elif mode == 'null-channel':
                    m['channels'] = None
                elif mode == 'wrong-state':
                    m['channels']['data']['locked'] ^= 1 << 4
                elif mode == 'wrong-slot':
                    m['channels']['pilot_events'] = [0]
                if mode in ('activity', 'both'):
                    del m['activity']
                elif mode == 'null-activity':
                    m['activity'] = None
                elif mode == 'wrong-activity':
                    m['activity']['decoded'] ^= 1 << 4
            if mode == 'other':
                marks[0]['events'] += 1
            index = header + b''.join((json.dumps(m)+'\n').encode() for m in marks)
            (out/'index').write_bytes(index)
            with db_session(db) as c:
                result = json.loads(c.execute('SELECT result FROM jobs WHERE id=?', (n,)).fetchone()[0])
                result['index_crc'] = zlib.crc32(index)
                c.execute('UPDATE jobs SET result=? WHERE id=?', (json.dumps(result), n))
            invalid = mode not in ('missing', 'channels', 'both', 'activity')
            self.call('verify', db, n, bad=invalid)
            evidence = self.call('incidents', db, n, bad=invalid)
            if not invalid:
                require(evidence == self.call('incidents', self.db, n), 'rebuilt event evidence differs')
            require((out/'index').read_bytes() == index, 'historical timeline modified on read')

    def fixtures(self):
        db = self.root/'旧版.sqlite3'
        epochs = legacy(db)
        before = digest(db)
        listing = json.loads(self.call('rune-list', db))
        require(len(listing) == 3 and listing[-1]['settings'] == '{}', 'legacy settings')
        self.reject(db, 2)
        self.reject(db, 3)
        self.call('rune-import', db, 1, db, bad=True)
        worker = self.root/'worker.sqlite3'
        iq = self.root/'同时接收.iq'
        iq.write_bytes(bytes(range(256))*4000)
        self.call('probe-history', worker, db, 1, 'L1CA', iq, '--rate', '2000000', '--prns', '4,9', '--interval-ms', '20')
        self.call('probe-history', worker, db, 1, bad=True)
        jobs = json.loads(self.call('jobs', worker))
        require([r['id'] for r in jobs] == [3, 2, 1] and not Path(f'{worker}.run-4').exists(), 'exit during import')
        require(list(map(json.loads,Path(f'{worker}.original.jsonl').read_bytes().splitlines())) == epochs, 'worker original')
        with db_session(worker) as c:
            c.execute("INSERT INTO jobs SELECT 4,started,config,'Importing',priority,result FROM jobs WHERE id=1")
        require(json.loads(self.call('jobs', worker))[0]['phase'] == 'Interrupted', 'import restart')
        self.call('verify', worker, 4, bad=True)
        self.call('delete', worker, 2)
        self.call('verify', worker, 1)
        self.call('verify', worker, 3)
        require(not Path(f'{worker}.run-2').exists() and iq.is_file(), 'deleted recording or retained copy')
        again = json.loads(self.call('rune-import', db, 1, worker))
        self.call('delete', worker, again['id'])
        later = json.loads(self.call('rune-import', db, 1, worker))
        require(later['id'] > again['id'] and later['summary']['history'] == again['summary']['history'], 'reused history ID')
        unchanged(db, before)
        n = self.copy(db, 1, dict(epochs=7, fixes=2, pvt_epochs=4, grids=1, simulated=True))
        check_incidents(epochs, self.call('incidents', self.db, n, '--evidence'))
        self.grid_index(n)
        replay = list(records(self.db, n))
        require([e['start_sample'] for e in epochs] == [e['sample'] for e in replay], 'zero-based clock')
        require(replay[3]['held_age_ms'] == 50 and replay[3]['candidates']['selected'] is None, 'stale position')
        require(replay[3]['rows'][2]['range'] is None and 'unaged_range' not in replay[3]['rows'][2], 'held range')
        require(replay[5]['rows'][2]['unaged_range'] == 23_400_123.5 and replay[5]['ranges'] == 0, 'unknown age promoted to a fix')
        require(replay[0]['peaks'][0]['axes']['best'] == 2 and replay[0]['peaks'][0]['grid'] == [1,2,9,4], 'grid')
        path = self.root/'source.jsonl'
        self.call('rune-export', db, 1, 'epochs', path)
        require(list(map(json.loads,path.read_bytes().splitlines())) == epochs, 'original snapshot')
        self.call('rune-export', db, 1, 'events', self.root/'none', bad=True)
        self.call('export', self.db, n, 'frames', self.root/'none', bad=True)
        require(not (self.root/'none').exists(), 'claimed missing payloads')
        self.call('compare', self.db, n, '-', '--ecef', '6378137,0,0', '--origins', 'recorded', bad=True)
        report = json.loads(self.call('compare', self.db, n, '-', '--ecef', '6378137,0,0'))['rows'][0]
        require(report['stats']['availability_percent'] == 50 and report['run']['declared_origin'] == 'Synthetic', report)
        require(report['stats']['scans'] == 3 and report['stats']['detections'] == 1, report)
        for table in ('observations', 'solutions', 'events', 'acquisition'):
            path = self.root/(table+'.csv')
            self.call('export', self.db, n, table, path)
            with path.open() as f:
                rows = list(csv.DictReader(f))
            require(rows and all(None not in row and None not in row.values() for row in rows), table)
            if table == 'observations':
                require(all(not row['pll_cycles'] and not row['code_error_chips'] and
                            (not row['doppler_hz'] if i == 20 else float(row['doppler_hz']) == 0)
                            for i, row in enumerate(rows)), 'zero and missing confused')
                require(float(rows[20]['cn0_dbhz']) == 42.5 and not rows[21]['cn0_dbhz'], 'independent measurements')
                require(not rows[14]['pseudorange_m'] and float(rows[22]['pseudorange_m']) == 23_400_123.5
                        and rows[22]['pvt_due'] == 'false', 'stale or unaged range')
            if table == 'solutions':
                require(rows[2]['speed_mps'] and not rows[2]['sigma_m'] and not rows[2]['ve_mps'] and
                        not rows[3]['x_m'] and rows[3]['retained_age_ms'] == '50', 'partial PVT')
                require(float(rows[2]['horizontal_sigma_m']) == 1.23 and float(rows[2]['vertical_sigma_m']) == 4.56
                        and rows[6]['raw_status'] == 'Need 5 sats' and not rows[6]['raw_x_m'], 'PVT status')
            if table == 'events':
                require([row['detail'] for row in rows] ==
                        [text for e in epochs for text in e['telemetry'].get('events', [])], 'original event text')
        unchanged(db, before)
        wal = self.root/'checkpoint.sqlite3'
        with db_session(db) as src, db_session(wal) as dest:
            src.backup(dest)
            require(dest.execute('PRAGMA journal_mode=WAL').fetchone() == ('wal',), 'WAL fixture')
        # This is a separate disposable database, never a supplied recording.
        log = Path(str(wal)+'-wal')
        log.touch()
        Path(str(wal)+'-shm').write_bytes(bytes(32768))
        frozen = digest(wal)
        require(json.loads(self.call('rune-list', wal)) == listing, 'checkpointed WAL catalog')
        self.call('rune-verify', wal, 1)
        unchanged(wal, frozen)
        log.write_bytes(b'not checkpointed')
        frozen = digest(wal)
        self.reject(wal, 1)
        unchanged(wal, frozen)
        for version in (1, 2, 3):
            db = self.root / f'v{version}.sqlite3'
            count = l5_source(db, version)
            before = digest(db)
            n = self.copy(db, 1, dict(version=version, epochs=count, limited_integrity=version==1, pvt_epochs=int(version==3)))
            row = json.loads(self.call('compare', self.db, n, '-', '--ecef', '6378137,0,0'))['rows'][0]
            expected = 0 if version == 3 else None
            require(row['publications'] == count and row['rune']['pvt_epochs'] == int(version==3) and
                    row['stats']['availability_percent'] == expected, 'L5 attempts')
            self.original(db, 1)
            unchanged(db, before)
            if version == 1:
                report = self.root/'v01.html'
                self.call('compare', self.db, f'1,{n}', report)
                require('V01 has no payload checksums' in report.read_text(), 'V01 warning')
                self.call('recompute-report', self.db, report, self.root/'v01-copy.html')
                require(report.read_bytes() == (self.root/'v01-copy.html').read_bytes(), 'V01 recomputation')
            folder = Path(f'{db}.l5-800101')
            for name in ('complete', 'offsets', 'records', 'epochs/complete', 'epochs/offsets', 'epochs/records'):
                file = folder/name
                raw = file.read_bytes()
                file.write_bytes(raw[:-1])
                self.reject(db, 1)
                file.write_bytes(raw)
            if version > 1:
                for name in ('records', 'epochs/records'):
                    file = folder/name
                    raw = file.read_bytes()
                    file.write_bytes(raw[:-1] + bytes([raw[-1] ^ 1]))
                    self.reject(db, 1)
                    file.write_bytes(raw)
                folder.rename(self.root/'saved')
                Path(f'{db}.l5-800102').rename(folder)
                self.reject(db, 1)
                folder.rename(Path(f'{db}.l5-800102'))
                (self.root/'saved').rename(folder)
                with db_session(db) as c:
                    c.execute('UPDATE l5_run_archives SET started_at=started_at+1 WHERE run_id=1')
            else:
                with db_session(db) as c:
                    c.execute('UPDATE analysis_runs SET snapshot=(SELECT snapshot FROM analysis_runs WHERE id=1) WHERE id=2')
            self.reject(db, 1)

        self.cm_preview()
        self.missing_levels()

    def cm_preview(self):
        """Rune's Reacquired is a peak. Only a later Locked can confirm it."""
        db = self.root/'cm.sqlite3'
        source_schema(db)
        cfg = compact(dict(signal='GPS-L2CM', prn=28, sample_rate_hz=10_230_000))
        src = compact(dict(File=dict(path='offline.dat', format='Int8')))
        period = 204_600
        epochs, events = [], []
        # Each trial starts with a refined prompt up to three samples
        # either side of the peak. The last trial ends at EOF without lock.
        for i, (state, kind, delta) in enumerate([
                ('PullIn', 'Acquired', 3), ('PullIn', None, 0), ('Locked', 'Locked', 0),
                ('Weak', None, 0), ('Lost', 'Lost', 0), ('PullIn', 'Reacquired', -2),
                ('Weak', None, 0), ('Searching', 'TrialFailed', 0), ('PullIn', 'Reacquired', 2),
                ('PullIn', None, 0), ('Locked', 'Locked', 0), ('Weak', None, 0),
                ('Lost', 'Lost', 0), ('PullIn', 'Reacquired', 3)]):
            t = (i + sum(i >= j for j in (5, 8, 13)))*period + 19
            epochs.append(dict(sample=t, delay_samples=t % period, doppler_hz=-125.5,
                               ratio=19.5, coherence=0.85, phase_error_rad=0.07, state=state))
            if kind:
                end = t - t % period + 2*period if delta else t + period + 3
                events.append(dict(sample=t+delta, delay_samples=(t+delta) % period, kind=kind,
                                   decision_sample_exclusive=end, doppler_hz=-125.5, ratio=37.0 if delta else 19.5))
        total = events[-1]['decision_sample_exclusive']
        cm = dict(signal='GPS-L2CM', prn=28, epoch_count=len(epochs), locked_epochs=2, candidates=4,
                  losses=2, trial_failures=1, reacquisition_candidates=3, reacquisitions=1, state='PullIn',
                  event_count=len(events), epochs=epochs, events=events)
        empty = dict(cm, epoch_count=0, locked_epochs=0, candidates=0, losses=0, trial_failures=0,
                      reacquisition_candidates=0, reacquisitions=0, state='Searching', event_count=0, epochs=[], events=[])
        trial = dict(empty, epoch_count=2, candidates=1, state='PullIn', event_count=1, epochs=epochs[:2], events=events[:1])
        single = dict(trial, epoch_count=1, epochs=epochs[:1])
        wrong = [*epochs[:-1], dict(epochs[-1], state='Locked')]
        broken = [dict(cm, state='Locked'), dict(cm, locked_epochs=3), dict(cm, event_count=len(events)+1),
                  dict(cm, reacquisition_candidates=2), dict(cm, losses=3), dict(cm, trial_failures=2),
                  dict(cm, candidates=2**32), dict(cm, events=[events[0], events[2], events[1], *events[3:]]),
                  dict(cm, events=[*events[:3], dict(events[3], kind='Acquired'), *events[4:]]),
                  dict(cm, events=[dict(events[0], decision_sample_exclusive=total), *events[1:]]),
                  dict(cm, epochs=[*epochs[:4], dict(epochs[4], coherence=1.01), *epochs[5:]])]
        with db_session(db) as c:
            for n, doc in enumerate((cm, dict(cm, epochs=wrong), dict(cm, epoch_count=len(epochs)-1, epochs=epochs[:-1]),
                                     dict(cm, events=[*events[:-1], dict(events[-1], delay_samples=17)]), empty,
                                     dict(empty, candidates=1), dict(empty, state='Locked'), *broken, trial, single), 1):
                snap = compact(dict(samples=total, epochs=[], scans=0, cm=doc))
                c.execute('INSERT INTO analysis_runs VALUES(?,?,?,?,?,?,?)', (n, src, 'Complete', 13000+n, total, snap, cfg))
        before = digest(db)
        n = self.copy(db, 1, dict(epochs=len(epochs), fixes=0, ranges=0, pvt_epochs=0, interval_ms=20))
        replay = list(records(self.db, n))
        require([e['sample'] for e in replay] == [e['sample'] for e in epochs], 'CM tracking clock')
        require(all(not e['pvt_due'] and e['rows'][0]['pilot'] is None and not e['symbols'] and
                    not e['frames'] and not e['ranges'] for e in replay), 'CM produced navigation data')
        rows = [x['event'] for x in map(json.loads, self.call('incidents', self.db, n, '--evidence').splitlines())]
        require([r['row']['epoch'] for r in rows] == [0, 2, 4, 5, 7, 8, 10, 12, 13], 'CM candidate epoch')
        require([r['incident'] for r in rows] == ['Started', 'Healthy', 'Confirmed', 'Detected', 'Trial',
                                                  'Detected', 'Restored', 'Confirmed', 'Detected'], rows)
        require(rows[2]['attempt'] == 3 and rows[2]['after'] is None and rows[4]['attempt'] == 5 and
                rows[4]['after'] == 10 and rows[7]['attempt'] == 8 and rows[7]['after'] is None, rows)
        path = self.root/'cm-events.csv'
        self.call('export', self.db, n, 'events', path)
        with path.open() as f:
            exported = list(csv.DictReader(f))
        require([r['kind'] for r in exported] == ['Acquired', 'Locked', 'Loss', 'Acquired', 'Rejected',
                                                  'Acquired', 'Recovered', 'Loss', 'Acquired'], exported)
        require([int(r['segment']) for r in exported] == [0, 0, 0, 1, 1, 1, 1, 1, 2], 'trial split a CM arc')
        for row, raw in zip(exported, events, strict=True):
            require(row['signal'] == row['component'] == 'GPS-L2CM' and row['detail'] == raw['kind'] and
                    row['satellite'] == 'G28' and int(row['event_sample']) == raw['sample'] and
                    all(float(row[k]) == raw[k] for k in ('decision_sample_exclusive','delay_samples','ratio','doppler_hz')),
                    ('CM event identity', row, raw))
        self.cm_render(n, 'cm-lock', 2)
        self.cm_views(n, epochs)
        path = self.root/'cm-observations.csv'
        self.call('export', self.db, n, 'observations', path)
        with path.open() as f:
            for row, raw in zip(csv.DictReader(f), epochs, strict=True):
                require(row['signal'] == 'GPS-L2CM' and row['range_status'] == 'Preview' and not row['cn0_dbhz'] and
                        float(row['ratio']) == raw['ratio'] and int(row['sample']) == raw['sample'] and
                        math.isclose(float(row['pll_cycles'])*math.tau, raw['phase_error_rad']), 'CM observations')
        n = self.copy(db, 5, dict(epochs=0, fixes=0, ranges=0, pvt_epochs=0, last=0))
        archive = Path(f'{self.db}.run-{n}')
        require((archive/'records').stat().st_size == 0 and len((archive/'index').read_bytes().splitlines()) == 1,
                'empty search must not invent tracking data')
        require(not self.call('replay', self.db, n) and not self.call('incidents', self.db, n), 'empty CM replay')
        self.call('replay', self.db, n, 0, bad=True)
        self.call('compare', self.db, n, '-', '--ecef', '6378137,0,0', bad=True)
        self.call('export', self.db, n, 'observations', self.root/'empty.csv')
        require(len((self.root/'empty.csv').read_bytes().splitlines()) == 1, 'empty CM observations')
        self.cm_render(n, 'cm-empty')
        self.cm_views(n, [])
        absent = self.root/'no-epoch.png'
        self.call('render', self.db, absent, n, 'navigation', 540, 520, 'zh', 'dark', 0, '--epoch', 0, bad=True)
        require(not absent.exists(), 'empty CM search rendered an epoch')
        self.empty_integrity(n, archive)
        self.call('delete', self.db, n)
        require(not archive.exists(), 'empty CM copy still on disk')
        for i in (2, 3, 4, *range(6, 8+len(broken))):
            self.reject(db, i)
        for i, short in enumerate((trial, single), 8+len(broken)):
            n = self.copy(db, i, dict(epochs=short['epoch_count'], fixes=0, pvt_epochs=0))
            self.cm_views(n, short['epochs'])
        unchanged(db, before)
        self.cm_tail(cfg, src, cm)

    def cm_views(self, run, epochs):
        readings = [(e['sample'], e['coherence'] if e['state'] == 'Locked' else None) for e in epochs]
        check_cm_views(self.call, self.db, run, self.root, readings, rune=True)

    def cm_render(self, run, name, epoch=None):
        for lang, theme, w, h in [('zh', 'dark', 540, 520), ('en', 'light', 1568, 900)]:
            file = self.root/f'{name}-{lang}.png'
            extra = ('G28', '--epoch', epoch) if epoch is not None else ()
            self.call('render', self.db, file, run, 'navigation', w, h, lang, theme, *extra)
            blob = file.read_bytes()
            require(blob[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('>II', blob[16:24]) == (w,h), 'CM screenshot')

    def empty_integrity(self, run, archive):
        # Only mutate temporary, independently imported data. Restore every
        # field before testing the next one and verify the original copy again.
        for name in ('records', 'index'):
            file = archive/name
            raw = file.read_bytes()
            file.write_bytes(raw + b'x')
            self.call('verify', self.db, run, bad=True)
            file.write_bytes(raw)
        with db_session(self.db) as c:
            saved = c.execute('SELECT result FROM jobs WHERE id=?', (run,)).fetchone()[0]
        for group, field, value in [('history', 'empty_cm', None), ('history', 'empty_cm', False),
                                    ('history', 'version', 2), ('history', 'samples', 3), ('history', 'pvt_epochs', 1),
                                    ('history', 'simulated', True), (None, 'fixes', 1), (None, 'frames', 1),
                                    (None, 'first', 0), (None, 'total', 0), (None, 'ranges', 1), (None, 'used', 1)]:
            obj = json.loads(saved)
            (obj[group] if group else obj)[field] = value
            with db_session(self.db) as c:
                c.execute('UPDATE jobs SET result=? WHERE id=?', (compact(obj), run))
            self.call('verify', self.db, run, bad=True)
        with db_session(self.db) as c:
            c.execute('UPDATE jobs SET result=? WHERE id=?', (saved, run))
        self.call('verify', self.db, run)

    def cm_tail(self, cfg, src, cm):
        # One independently capped event ring starts on the second lock with
        # its candidate already evicted. The epoch ring still has both arcs.
        period = 204_600
        db = self.root/'cm-tail.sqlite3'
        source_schema(db)
        epochs, events = [], []
        def append(state, kind):
            t = (len(epochs)+len(events))*period + 19
            epochs.append(dict(cm['epochs'][0], state=state, sample=t))
            if kind:
                events.append(dict(cm['events'][0], kind=kind, sample=t, delay_samples=t % period, decision_sample_exclusive=t+period+3,
                                   ratio=37.0 if kind.endswith('cquired') else 19.5))
        for label in ('Acquired', 'Reacquired'):
            for state, kind in [('PullIn', label), ('PullIn', None), ('Locked', 'Locked'), ('Weak', None), ('Lost', 'Lost')]:
                append(state, kind)
        for _ in range(2047):
            append('Weak', 'Reacquired')
            append('Searching', 'TrialFailed')
        require(len(events)==4100 and events[-4096]['kind']=='Locked', 'event fixture boundary')
        suffix = dict(cm, state='Searching', epoch_count=len(epochs), epochs=epochs, event_count=len(events),
                      events=events[-4096:], candidates=2049, reacquisition_candidates=2048, trial_failures=2047)
        # Conversely, when epochs roll off before events, retain the original
        # event samples and disclose the missing part of the tracking history.
        trail = [dict(cm['epochs'][2], sample=i*period+19) for i in range(3,32771)]
        long = dict(cm, state='Locked', epoch_count=32771, locked_epochs=32769, epochs=trail, event_count=2,
                    events=cm['events'][:2], candidates=1, losses=0, reacquisitions=0, reacquisition_candidates=0, trial_failures=0)
        with db_session(db) as c:
            for n, doc in enumerate((suffix, long, dict(suffix, event_count=4101), dict(long, locked_epochs=32767)), 1):
                total = doc['epochs'][-1]['sample']+period+3
                raw = compact(dict(samples=total, epochs=[], scans=0, cm=doc))
                c.execute('INSERT INTO analysis_runs VALUES(?,?,?,?,?,?,?)', (n, src, 'Complete', 15000+n, total, raw, cfg))
        before = digest(db)
        n = self.copy(db, 1, dict(epochs=len(epochs)))
        rows = [x for e in records(self.db, n) for x in e['events']]
        require(len(rows)==4096 and rows[0]['kind']=='Recovered' and rows[0]['segment']==rows[1]['segment']==1 and
                rows[-1]['segment']==2 and all(x['sample']==y['sample'] for x,y in zip(rows,suffix['events'],strict=True)),
                'lost CM trial history at event boundary')
        self.cm_views(n, epochs)
        audit = json.loads(self.call('rune-verify', db, 2))
        require(audit['epochs']==32768 and '32,768' in audit['warning'], 'CM epoch ring boundary')
        for i in (3, 4):
            self.reject(db, i)
        unchanged(db, before)

    def missing_levels(self):
        first, gap, rest = ('42', '42', '0'), (None, 'NaN', '0'), ('38', '38', '0')
        for version in (2, 3):
            db = self.root / f'missing-v{version}.sqlite3'
            count = l5_source(db, version, [first, gap, rest, rest])
            before = digest(db)
            n = self.copy(db, 1, dict(version=version, epochs=count))
            self.original(db, 1)
            epochs = list(records(self.db, n))
            reading = epochs[1]['rows'][0]['pilot']['reading']
            require(not reading['reported']['cn0'] and reading['hz'] == 0 and epochs[1]['locks'] == 1,
                    'gap must preserve lock and zero Doppler')
            marks = Path(f'{self.db}.run-{n}/index').read_bytes().splitlines()[1:]
            require([json.loads(m)['levels'] for m in marks[:3]] == [[3, 168], [], [3, 152]], 'C/N0 gap in timeline')
            output = self.root / f'levels-v{version}.csv'
            self.call('export', self.db, n, 'observations', output)
            with output.open() as f:
                rows = list(csv.DictReader(f))
            require(len(rows) == count and not rows[1]['cn0_dbhz'] and float(rows[1]['doppler_hz']) == 0 and
                    float(rows[2]['cn0_dbhz']) == 38, 'gap in observations')
            row = json.loads(self.call('compare', self.db, n, '-', '--ecef', '6378137,0,0'))['rows'][0]
            require(math.isclose(row['stats']['mean_cn0_dbhz'], 38+4/(count-1)), 'gap in experiment mean')
            unchanged(db, before)
        for name, version, invalid, last in (
                ('legacy', 1, gap, rest), ('tail', 2, rest, gap), ('absent', 2, ('absent', 'NaN', '0'), rest),
                ('known', 2, ('39', 'NaN', '0'), rest), ('zero', 2, (None, '0', '0'), rest),
                ('different', 3, ('42', '43', '0'), rest), ('other', 3, (None, 'NaN', '1'), rest),
                ('infinite', 3, (None, 'inf', '0'), rest), ('bad-number', 2, ('NaN', 'NaN', '0'), rest)):
            db = self.root / f'bad-cn0-{name}.sqlite3'
            l5_source(db, version, [first, invalid, rest, last])
            before = digest(db)
            self.reject(db, 1)
            unchanged(db, before)

    def originals(self, db, ids):
        before = digest(db)
        listing = json.loads(self.call('rune-list', db))
        for n in ids or [row['id'] for row in listing if row['outcome'] == 'Complete']:
            entry = next(x for x in listing if x['id'] == n)
            run = self.copy(db, n, {})
            with db_session(db.resolve().as_uri()+'?mode=ro&immutable=1', uri=True) as c:
                doc = json.loads(c.execute('SELECT snapshot FROM analysis_runs WHERE id=?', (n,)).fetchone()[0])
            section = next((doc[k] for k in ('l2c','components','cm') if k in doc), doc)
            original = section['epochs']
            evidence = None
            if entry['config']['family'] == 'L1Ca':
                evidence = check_incidents(original, self.call('incidents', self.db, run, '--evidence'))
            if entry['config']['preview']:
                self.cm_views(run, original)
                events = [x['event'] for x in map(json.loads, self.call('incidents', self.db, run).splitlines())]
                evidence = Counter(x['incident'] for x in events)
                require(len(events) == len(section['events']), 'CM event count')
                for raw, item in zip(section['events'], events, strict=True):
                    require(item['sample'] == raw['sample'] and item['prn'] == section['prn'], 'CM source event')
                    if raw['kind'] == 'Reacquired':
                        require(item['incident'] == 'Detected' and item['kind'] == 'Acquired', 'premature CM lock')
            if 'archive_id' in section:
                self.original(db, n)
                original = (json.loads(data) for _,data in payload(Path(f"{db}.l5-{section['archive_id']}")/'epochs/records'))
            fixes = ranges = count = attempts = 0
            for raw, new in itertools.zip_longest(original, records(self.db, run)):
                require(raw is not None and new is not None, 'different epoch counts')
                count += 1
                require(new['sample'] == raw.get('sample', raw.get('start_sample')), 'sample')
                if 'telemetry' in raw:
                    t = raw['telemetry']
                    pos = t.get('position') or {}
                    age = pos.get('age_ms')
                    due = (t.get('pvt_age_ms') if t.get('pvt_age_ms') is not None else age) == 0 and not age
                    require(new['pvt_due'] == due, 'fresh PVT')
                    fix = pos if due and pos else None
                    require(new['locks'] == sum(s['channel'] == 'Healthy' for s in t.get('satellites', [])), 'L1 locks')
                    require([ev['detail'] for ev in new['events']] == t.get('events', []), 'event text')
                    require(new['rms_dbfs'] == raw.get('rms_dbfs') and new['iq'] == t.get('iq'), 'IQ level and histogram')
                    tracks = {x['prn']: x for x in t.get('tracks', [])}
                    for row in new['rows']:
                        ch = row['data']
                        track = tracks.get(row['prn'], {})
                        profile = track.get('profile') or {}
                        sides = profile.get('sides_i') if ch['reading'] and profile.get('iq') else None
                        expected = dict(early=sides[0], late=sides[1]) if sides else None
                        require(ch.get('sides_i') == expected, ('signed I arms', n, count, row['prn']))
                        if sides:
                            require(ch['profile'] == [dict(i=i, q=q) for i, q in profile['iq']], 'complex profile')
                            require(ch['reading']['early']['i'] == track['early'] and
                                    ch['reading']['late']['i'] == track['late'], 'arm magnitudes')
                    old_nav = t.get('nav_global') or {}
                    require(all(new['nav_global'][k] == v for k,v in old_nav.items()), 'navigation summary')
                    if fix and fix.get('utc'):
                        require(new['recorded_pvt']['utc'] == fix['utc'], 'original UTC')
                    if due:
                        for candidate in t.get('candidates', []):
                            require(new['recorded_pvt'][candidate['kind'].lower()] == candidate['status'], 'candidate reason')
                else:
                    fix = raw.get('position', raw.get('solution'))
                if entry['config']['preview']:
                    row, = new['rows']
                    read = row['data']['reading']
                    require(not new['pvt_due'] and not row['pilot'] and row['status'] == 'Preview' and
                            row['recorded']['channel'] == raw['state'] and row['recorded']['ratio'] == raw['ratio'] and
                            read['origin'] == raw['sample'] and math.isclose(read['code']*20, raw['delay_samples']) and
                            read['lock'] == raw['coherence'] and read['hz'] == raw['doppler_hz'] and
                            math.isclose(read['pll']*math.tau, raw['phase_error_rad']), 'CM diagnostics')
                if entry['config']['family'] == 'L5':
                    due = fix is not None or raw['status'] == 'rejected'
                    require(new['pvt_due'] == due, 'L5 PVT status')
                    attempts += due
                    require(all(frame['publication_only'] for frame in new['frames']), 'L5 unknown decision edge')
                chosen = new['candidates']['selected']
                require(bool(fix) == bool(chosen), 'unexpected candidate')
                if fix:
                    fixes += 1
                    f = new['candidates'][chosen.lower()]
                    if fix.get('ecef'):
                        require(math.dist(list(map(float, fix['ecef'])), [f['ecef'][k] for k in 'xyz']) < 1e-7, 'ECEF')
                    if 'telemetry' in raw:
                        require(f['reported']['scalar_speed'] == fix.get('speed_mps') and
                                f['reported']['horizontal_sigma'] == fix.get('horizontal_sigma_m') and
                                f['reported']['vertical_sigma'] == fix.get('vertical_sigma_m'), 'precision and speed')
                channels = raw.get('sats', raw.get('channels'))
                if channels is not None:
                    for channel, row in itertools.zip_longest(channels, new['rows']):
                        require(channel is not None and row is not None, 'different channel counts')
                        require(row['prn'] == channel['prn'] and row['used'] == channel['used'], 'use flags')
                        value = (channel.get('range') or {}).get('metres', channel.get('pseudorange_m'))
                        require(row['range'] == (float(value) if value is not None else None), 'range')
                        if 'cl_phase' in channel:
                            require(row['recorded']['cl_phase'] == channel['cl_phase'], 'CL')
                        if channel.get('pilot') and 'nh20' in channel['pilot']:
                            require(row['health'] == channel['pilot']['healthy'] and row['l1_healthy'] == channel['pilot'].get('l1_healthy'), 'MT10')
                ranges += new['ranges']
            if entry['config']['family'] == 'L5':
                row = json.loads(self.call('compare', self.db, run, '-', '--ecef', '6378137,0,0'))['rows'][0]
                expected = 100*fixes/attempts if attempts else None
                require(row['rune']['pvt_epochs'] == attempts and row['stats']['availability_percent'] == expected, row)
                path = self.root / f'frames-{run}.csv'
                self.call('export', self.db, run, 'frames', path)
                with path.open() as f:
                    for frame in csv.DictReader(f):
                        require(len(frame['bits']) == 300 and not any(frame[k] for k in
                                ('corrected','inverted','page','decision_sample_exclusive')), 'L5 frame fields')
            signal = 'GPS-L2CM' if entry['config']['preview'] else entry['config']['family']
            print(json.dumps(dict(signal=signal, id=n, epochs=count, fixes=fixes, ranges=ranges,
                                  incidents=evidence)), flush=True)
        unchanged(db, before)


def rune_source(spec):
    # A Windows drive colon is part of the path, even without an ID suffix.
    path, sep, ids = spec.rpartition(':')
    if not sep or PureWindowsPath(spec).drive == path + ':':
        return Path(spec), []
    selected = list(map(int, ids.split(',')))
    if not path or min(selected) <= 0:
        raise ValueError('Expected a closed database path and positive run IDs')
    return Path(path), selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--threads', type=int, default=4)
    parser.add_argument('--rune', action='append', default=[], type=rune_source, help='closed, checkpointed DB[:ID,ID...]')
    parser.add_argument('--plan', action='store_true')
    args = parser.parse_args()
    cases = args.rune
    missing = [str(p) for p in [args.binary, *(db for db, _ in cases)] if not p.is_file()]
    if args.plan:
        print(json.dumps(dict(generated=['legacy', 'cm', 'v01','v02','v03'], databases=len(cases), missing=missing)))
        return
    require(not missing, missing)
    qa = ROOT/'target/qa'
    qa.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='blood-history-', dir=qa) as folder:
        tests = Checks(Path(folder), args.binary.resolve(), args.threads)
        tests.fixtures()
        for db, ids in cases:
            tests.originals(db, ids)
        print(json.dumps(dict(passed=tests.total, originals=len(cases), threads=args.threads)))


if __name__ == '__main__':
    main()
