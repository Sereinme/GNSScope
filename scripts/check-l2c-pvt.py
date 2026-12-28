"""macOS Rune GPS-L2C acceptance. Use a fresh directory below target/qa.

python3 -B scripts/check-l2c-pvt.py --binary PATH --out target/qa/l2c-01
"""

import argparse
import hashlib
import json
import math
import os
import platform
import runpy
import shutil
import sqlite3
import subprocess
import sys
import time
from contextlib import closing
from datetime import datetime, timedelta
from itertools import groupby, zip_longest
from pathlib import Path
from statistics import fmean

from qa_common import MIXED, MIXED_SHA256, ROOT, digest, new_output, require, save

HERE = Path(__file__).resolve()
QA = ROOT / 'target/rc070/round4/qa'
REPLAY = HERE.with_name('check-signal-replay.py')
old = runpy.run_path(str(REPLAY))
tap = old['tap']
RATE = 10_230_000


def identity(binary):
    stat = binary.stat()
    uuid = subprocess.check_output(['/usr/bin/dwarfdump', '--uuid', binary], text=True).strip()
    require(uuid.startswith('UUID:'), 'Missing Mach-O UUID')
    return dict(path=str(binary), sha256=digest(binary), bytes=stat.st_size, mtime_ns=stat.st_mtime_ns,
                inode=stat.st_ino, device=stat.st_dev, uuid=uuid,
                file=subprocess.check_output(['/usr/bin/file', '-b', binary], text=True).strip())


def record_hashes(db):
    # Include all persisted columns (including started_at, scans and detected).
    old['checkpointed'](db)
    with closing(sqlite3.connect(db.as_uri() + '?mode=ro&immutable=1', uri=True)) as conn:
        rows = conn.execute('SELECT * FROM analysis_runs ORDER BY id')
        columns = [c[0] for c in rows.description]
        return {str(row[columns.index('id')]): {
            key: hashlib.sha256(json.dumps(value, ensure_ascii=False).encode()).hexdigest()
            for key, value in zip(columns, row)} for row in rows}


def legacy(binary, out, report):
    for key in ('DEMO', 'L1', 'BASE', 'CM'):
        path = old[key]
        require(digest(path) == old['FIXTURES'][path], f'Changed legacy fixture {path}')
    for key in ('DEMO', 'L1'):
        db, _ = old['legacy'](binary, out, old[key], report)
        require(record_hashes(db) == record_hashes(old[key]), f'Changed {key} record')
    old['checkpointed'](MIXED)
    db = out / 'runs.sqlite3'
    shutil.copyfile(MIXED, db)
    require(digest(db) == digest(MIXED), 'Mixed legacy copy mismatch')
    report['original'] = record_hashes(db)
    l1, cm = old['records'](db)
    require([l1] == old['records'](old['L1']), 'Unexpected mixed L1 record')
    snapshot = old['cm_snapshot'](cm, frozen_copy=report['inputs'][str(MIXED)] == MIXED_SHA256)
    _, path, _, _ = old['launch'](binary, db, 'legacy-cm', [tap(.25, 'record-2'), tap(.8, 'last-epoch')],
                                  [l1, cm], report, export_key='cm-export', record_id=2)
    report['legacy-cm'].update(old['check_cm_csv'](path, snapshot))
    require(record_hashes(db) == report['original'], 'Changed legacy CM or L1 record')
    return db


def desktop(binary, db, stage, events, audit):
    folder = db.parent / stage
    folder.mkdir()
    home = folder / 'home'
    env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(folder / 'tmp'),
               XDG_CONFIG_HOME=str(home / 'config'), XDG_DATA_HOME=str(home / 'data'),
               XDG_CACHE_HOME=str(home / 'cache'), GNSSCOPE_RUNE_LIBRARY=str(db),
               GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', LC_ALL='C', PATH='/usr/bin:/bin')
    for key in ('HOME', 'TMPDIR', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'):
        Path(env[key]).mkdir()
    script, tree, png, log = (folder / name for name in ('input.json', 'run.tree.json', 'run.png', 'run.log'))
    save(script, events)
    cmd = [str(binary), '--size', '1568x900', '--scale', '1', '--chrome', '--at',
           str(events[-1]['t'] + 1.2), '--script', str(script), '--tree', str(tree), '--snap', str(png)]
    save(folder / 'command.json', dict(argv=cmd, env=env, cwd=str(folder)))
    print(folder, flush=True)
    start = time.monotonic()
    with log.open('x') as f:
        result = subprocess.run(cmd, cwd=folder, env=env, stdout=f, stderr=f, timeout=2000)
    audit.update(wall_s=time.monotonic() - start, exit_code=result.returncode)
    require(result.returncode == 0, f'{stage}: see {log}')
    view = json.loads(tree.read_text())
    require(not view['warnings'] and view['viewport'] == [1568, 900] and view['scale'] == 1
            and png.stat().st_size > 10000, f'{stage}: invalid render or tree warnings')
    return {e['key']: e.get('text') for e in view['elements'] if e.get('key')}


def choose(iq):
    # Raw copies (including the zero input) need a choice. The LabSat pair
    # already selects the only available band and has no signal button.
    select = [] if iq.with_suffix('.ini').is_file() else [tap(2, 'signal-l2c')]
    return [tap(.25, 'new-analysis'), tap(.85, 'choose-data'),
            dict(t=1.2, type='file-dialog', path=str(iq)), *select,
            dict(t=2.4, type='mark', name='configured', key='l2c-configuration', wait_s=15)]


def exercise(binary, db, stage, record, previous, report, iq=None):
    audit = report[stage] = {}
    key = f'record-{record}'
    events = []
    if iq:
        events = [*choose(iq), tap(2.85, 'start-analysis'), dict(t=3.3, type='move', key=key, wait_s=1800)]
    t = 4 if iq else .35
    path = db.parent / stage / 'l2c.csv'
    events.extend([tap(t, key), dict(t=t+.2, type='mark', name='active', key=f'replay-view-{record}', wait_s=45),
                   dict(t=t+.3, type='mark', name='loaded', key='l2c-diagnostics', wait_s=45),
                   tap(t+.8, 'l2c-last'), tap(t+1.45, 'l2c-export'),
                   dict(t=t+1.85, type='file-dialog', path=str(path))])
    labels = desktop(binary, db, stage, events, audit)
    saved = record_hashes(db)
    require(saved.keys() == previous.keys() | {str(record)} and all(saved[k] == v for k, v in previous.items()),
            f'{stage}: changed historical record or unexpected run count')
    audit.update(unchanged=list(previous), record=saved[str(record)],
                 labels={k: v for k, v in labels.items() if k.startswith('l2c-') or k in ('run-status', 'cursor-time')})
    require(labels.get('run-status') in ('Replay · Complete', '回放 · 已完成') and key in labels
            and labels.get('run-signal') == 'GPS-L2C'
            and 'l2c-diagnostics' in labels and 'cm-diagnostics' not in labels, f'{stage}: wrong replay')
    if not iq:
        require(f'stage=replay_load record={record} result=sqlite' in (path.parent / 'run.log').read_text(),
                'Missing SQLite reload evidence')
    audit['csv_sha256'] = digest(path)
    return path, saved


HEADER = 'signal epoch sample processed_samples status'.split()
POSITION = 'gps_week gps_sow lat_deg lon_deg height_m x_m y_m z_m clock_bias_s'.split()
VELOCITY = 'vx_mps vy_mps vz_mps clock_drift_sps'.split()
DOP = 'gdop pdop hdop vdop tdop'.split()
QUALITY = [*DOP, 'residual_rms_m']
SOLUTION = [*POSITION, *VELOCITY, 'n_sats', *QUALITY]
CHANNEL = ('prn cm_locked cl_locked cl_phase frames message_type ephemeris pseudorange_m '
           'doppler_hz cn0_dbhz used residual_m').split()
BOOL = {'cm_locked', 'cl_locked', 'ephemeris', 'used'}
EXTRA = 'next_tow_s week toe_s jitter_chips residual_mps segment symbol_sample frame_start_sample ratio soft'.split()


def check_snapshot(epoch, rows):
    where = f'Epoch {rows[0]["epoch"]}'
    channels = epoch['channels'] or [None]
    require(len(rows) == len(channels), f'{where}: channel count')
    common = {k: epoch[k] for k in ('sample', 'processed_samples', 'status')}
    solution, velocity = epoch['solution'], epoch['velocity']
    require(bool(solution) == (epoch['status'] == 'fix'), f'{where}: inconsistent saved solution')
    for keys, values in [(POSITION[:2], epoch['gps_time']), (['receiver_week', 'receiver_sow'], epoch['receiver_time']),
                         (POSITION[2:5], solution and solution['lla_deg_m']), (POSITION[5:8], solution and solution['ecef']),
                         (VELOCITY[:3], velocity and velocity['ecef_mps']),
                         (['east_mps', 'north_mps', 'up_mps'], velocity and velocity['enu_mps'])]:
        require(values is None or len(values) == len(keys), f'{where}: vector width {keys}')
        common.update(zip(keys, values or [None]*len(keys)))
    for k in ['clock_bias_s', 'n_sats', *DOP[:4], 'residual_rms_m']:
        common[k] = solution and solution[k]
    common['clock_drift_sps'] = velocity and velocity['clock_drift_sps']
    for row, channel in zip(rows, channels):
        expected = dict(common)
        expected.update({k: channel and channel[k] for k in CHANNEL + EXTRA})
        tx = channel and channel['transmit_time']
        expected['tx_week'], expected['tx_sow'] = tx or (None, None)
        for k, v in expected.items():
            if v is None:
                ok = row[k] == ''
            elif k == 'status' or k in BOOL:
                ok = row[k] == str(v).lower()
            else:
                ok = math.isfinite(float(v)) and float(row[k]) == float(v)
            require(ok, f'{where} PRN {row["prn"]}: {k} differs from snapshot')


def rms(values):
    return math.sqrt(fmean(x*x for x in values))


def spread(values):
    ordered = sorted(values)
    return dict(min=ordered[0], mean=fmean(values), p95=ordered[math.ceil(.95*len(values))-1], max=ordered[-1])


def finite(row, keys):
    for key in keys:
        require(row[key] and math.isfinite(float(row[key])), f'Epoch {row["epoch"]}: invalid {key}')


def check_solution(row, residuals):
    where = f'Epoch {row["epoch"]}'
    if row['status'] != 'fix':
        require(not residuals and row['n_sats'] in ('', '0') and
                not any(row[k] for k in SOLUTION if k != 'n_sats'), f'{where}: solution without fix')
        return None
    finite(row, [*POSITION, *QUALITY])
    require(int(row['n_sats']) == len(residuals) >= 4, f'{where}: independent used PRNs')
    require(int(row['gps_week']) > 0 and 0 <= float(row['gps_sow']) < 604800, f'{where}: GPS time')
    corrected = ((int(row['receiver_week']) - int(row['gps_week'])) * 604800 + float(row['receiver_sow'])
                 - float(row['clock_bias_s']))
    require(abs(corrected - float(row['gps_sow'])) < 1e-8, f'{where}: receiver clock correction')
    g, p, h, v, t = (float(row[k]) for k in DOP)
    require(min(g, p, h, v, t) > 0 and abs(p-math.hypot(h, v)) < 1e-5 and abs(g-math.hypot(p, t)) < 1e-5,
            f'{where}: inconsistent DOP')
    require(float(row['residual_rms_m']) >= 0 and abs(rms(residuals)-float(row['residual_rms_m'])) < 1e-5,
            f'{where}: residual RMS mismatch')
    # Check WGS84 coordinate representations against each other without a reference location.
    lat, lon = (math.radians(float(row[k])) for k in ('lat_deg', 'lon_deg'))
    require(abs(lat) <= math.pi/2 and abs(lon) <= math.pi, f'{where}: invalid latitude or longitude')
    height = float(row['height_m'])
    e2 = 6.69437999014e-3
    n = 6378137 / math.sqrt(1-e2*math.sin(lat)**2)
    radius = (n+height)*math.cos(lat)
    xyz = tuple(float(row[k]) for k in ('x_m', 'y_m', 'z_m'))
    require(math.dist(xyz, (radius*math.cos(lon), radius*math.sin(lon),
                            (n*(1-e2)+height)*math.sin(lat))) < 1, f'{where}: inconsistent ECEF and LLA')
    if any(row[k] for k in VELOCITY):
        finite(row, VELOCITY)
    return xyz


def check_csv(path, epochs, samples, negative):
    groups = groupby(old['csv_rows'](path), lambda r: int(r['epoch']))
    last_sample = -1
    last_processed = 0
    counts, symbols, frame_counts, message_types = {}, {}, {}, {}
    max_joint = 0
    prns = {k: set() for k in ('cm_locked', 'cl_locked', 'cnav', 'ephemeris', 'used', 'both_locked')}
    fixes, points, residuals, used_counts = [], [], [], []
    velocities = rows_total = 0
    for index, (group, epoch) in enumerate(zip_longest(groups, epochs), 1):
        where = f'{path}: epoch {index}'
        require(group and epoch and group[0] == index, f'{where}: missing or extra epoch')
        rows = list(group[1])
        rows_total += len(rows)
        head = rows[0]
        require(head.keys() >= set(HEADER + SOLUTION + CHANNEL), f'{where}: CSV schema')
        sample, processed = int(head['sample']), int(head['processed_samples'])
        status = head['status']
        require(head['signal'] == 'GPS-L2C' and status in ('tracking', 'cnav', 'insufficient', 'rejected', 'fix'),
                f'{where}: wrong signal or status')
        require(last_sample < sample <= processed <= samples and last_processed <= processed and processed > 0,
                f'{where}: sample order or range')
        last_sample, last_processed = sample, processed
        counts[status] = counts.get(status, 0) + 1
        check_snapshot(epoch, rows)
        seen, used, errors, joint = set(), set(), [], set()
        for row in rows:
            require(all(row[k] == head[k] for k in HEADER + SOLUTION), f'{where}: differing epoch values')
            if not row['prn']:
                require(len(rows) == 1 and not any(row[k] for k in CHANNEL), f'{where}: malformed empty row')
                continue
            prn = int(row['prn'])
            require(1 <= prn <= 32 and prn not in seen, f'{where}: invalid or duplicate PRN {prn}')
            seen.add(prn)
            for k in BOOL:
                require(row[k] in ('true', 'false'), f'{where}: invalid {k}')
                if row[k] == 'true':
                    prns[k].add(prn)
            finite(row, [k for k in CHANNEL if k not in BOOL and row[k]])
            require((row['cl_locked'] == 'true') == bool(row['cl_phase']) and
                    (not row['cl_phase'] or 0 <= int(row['cl_phase']) < 75), f'{where}: CL phase')
            if row['cl_locked'] == row['cm_locked'] == 'true':
                prns['both_locked'].add(prn)
                joint.add(prn)
            if row['symbol_sample']:
                symbol = float(row['symbol_sample'])
                require(symbols.get(prn, -math.inf) <= symbol < processed, f'{where}: G{prn:02} symbol order')
                symbols[prn] = symbol
            frames = int(row['frames'])
            require(frames >= frame_counts.get(prn, 0), f'{where}: CNAV frame count')
            frame_counts[prn] = frames
            if row['message_type']:
                require(frames > 0, f'{where}: message without CRC frame')
                require(0 <= int(row['message_type']) <= 63, f'{where}: CNAV type')
                message_types.setdefault(prn, set()).add(int(row['message_type']))
                prns['cnav'].add(prn)
            if row['used'] == 'true':
                require(row['cm_locked'] == row['ephemeris'] == 'true' and frames > 0 and prn in prns['cnav'],
                        f'{where}: used G{prn:02} without CM or CNAV ephemeris')
                finite(row, ['residual_m', 'doppler_hz', 'cn0_dbhz', 'pseudorange_m', 'symbol_sample', 'week', 'toe_s'])
                require(float(row['pseudorange_m']) > 0, f'{where}: pseudorange')
                used.add(prn)
                errors.append(float(row['residual_m']))
            else:
                require(not row['residual_m'], f'{where}: residual for unused satellite')
        max_joint = max(max_joint, len(joint))
        xyz = check_solution(head, errors)
        if xyz:
            require(not negative, f'{where}: false fix on zero IQ')
            fixes.append(head)
            points.append(xyz)
            residuals.extend(errors)
            used_counts.append(len(used))
            velocities += int(bool(head['vx_mps']))
    require(epochs, 'Empty L2C run')
    metrics = dict(epochs=len(epochs), rows=rows_total, statuses=counts, samples=samples, duration_s=samples/RATE,
                   last_sample=last_sample, last_processed=last_processed, fixes=len(fixes), velocity_epochs=velocities,
                   max_simultaneous_cm_cl=max_joint, max_crc_frames=frame_counts,
                   cnav_message_types={p: sorted(v) for p, v in message_types.items()},
                   fix_fraction=len(fixes)/len(epochs), prns={k: sorted(v) for k, v in prns.items()})
    if negative:
        require(not any(prns.values()), 'Unexpected lock or navigation on zero IQ')
        return metrics
    require(len(points) >= 2 and velocities and max_joint >= 4 and all(len(v) >= 4 for v in prns.values()),
            f'Insufficient CM/CL, CNAV, PVT or velocity evidence: {metrics}')
    first = fixes[0]
    center = tuple(map(fmean, zip(*points)))
    distances = [math.dist(p, center) for p in points]
    metrics.update(ttff_s=int(first['sample'])/RATE, first_fix_processed_s=int(first['processed_samples'])/RATE,
                   last_fix_s=int(fixes[-1]['sample'])/RATE, used_satellites=spread(used_counts),
                   fix_fraction_since_first=len(points)/(len(epochs)-int(first['epoch'])+1),
                   residual_rms_m=rms(residuals), absolute_residual_m=spread(list(map(abs, residuals))),
                   quality={k: spread([float(r[k]) for r in fixes]) for k in QUALITY},
                   position_scatter=dict(reference='sample mean ECEF, no accuracy inference', center_m=center,
                                         rms_3d_m=rms(distances), distance_m=spread(distances)),
                   first_fix={k: first[k] for k in HEADER + SOLUTION},
                   first_velocity={k: next(r for r in fixes if r['vx_mps'])[k] for k in ['epoch', *VELOCITY]})
    return metrics


def inspect_record(db, record, iq, path, negative, report):
    row = old['records'](db)[-1]
    require(row[:2] == (record, 'Complete'), f'Record {record}: {row[1]} {row[4]}')
    require(json.loads(row[2]) == {'File': {'path': str(iq), 'format': 'Int8'}}, 'Wrong recording source')
    settings, run = map(json.loads, row[-2:])
    expected = dict(signal='GPS-L2C', sample_rate_hz=RATE, intermediate_frequency_hz=0, duration_ms=0, prn=0,
                    auto_discover_colocated_nav=False, use_rinex_nav_environment=False)
    require(all(settings[k] == v for k, v in expected.items()) and settings.get('initial_position_lla_deg_m') is None,
            'Wrong settings or external assistance enabled')
    require(row[3] == run['samples'] == iq.stat().st_size//2 and not run.get('cm') and not run['epochs']
            and run['detection'] is None,
            'Incomplete recording or unrelated signal data')
    report.update(settings=settings, **old['fingerprint'](row))
    epochs = run['l2c']['epochs']
    # The receiver publishes at 5 Hz plus the end of the final partial interval.
    step = RATE // 5
    require(len(epochs) == (row[3]+step-1)//step and
            all(e['sample'] == min(i*step, row[3]) for i, e in enumerate(epochs, 1)),
            'Missing observation intervals or recording endpoint')
    report['metrics'] = check_csv(path, epochs, row[3], negative)
    return epochs


def check_view(labels, epoch):
    def triple(numbers):
        return '   '.join(f'{float(n):.3f}' for n in numbers)

    def scientific(value):
        mantissa, exponent = f'{float(value):.4e}'.split('e')
        return f'{mantissa}e{int(exponent)}'

    require(labels['cursor-time'] == f'{epoch["sample"]/RATE:.3f} s', 'Wrong replay sample')
    require(all(f'l2c-g{c["prn"]:02}' in labels for c in epoch['channels']), 'Missing satellite row')
    p, v = epoch['solution'], epoch['velocity']
    require((labels['l2c-status'] in ('Position fix', '已定位')) == bool(p), 'Wrong fix indicator')
    expected = dict.fromkeys(('position', 'ecef', 'velocity', 'time', 'utc', 'clock', 'dop', 'quality'), '—')
    if p:
        lat, lon, height = map(float, p['lla_deg_m'])
        week, sow = epoch['gps_time']
        stamp = datetime(1980, 1, 6) + timedelta(weeks=week, milliseconds=round(float(sow)*1000), seconds=-18)
        expected['utc'] = stamp.isoformat(' ', timespec='milliseconds')
        drift = scientific(v['clock_drift_sps']) + ' s/s' if v else '—'
        expected.update(position=f'{lat:.8f}°   {lon:.8f}°   {height:.3f} m', ecef=triple(p['ecef']),
                        time=f'{week}   {float(sow):.9f} s', clock=f'{scientific(p["clock_bias_s"])} s   /   {drift}',
                        dop='   '.join(f'{k.upper()} {float(p[k]):.2f}' for k in DOP[:4]),
                        quality=f'{p["n_sats"]}   /   {float(p["residual_rms_m"]):.3f} m')
    if v:
        expected['velocity'] = f'ECEF   {triple(v["ecef_mps"])}     ENU   {triple(v["enu_mps"])}'
    for key, text in expected.items():
        actual = labels.get('l2c-' + key)
        require(actual == text, f'Wrong displayed {key}: {actual!r} expected {text!r}')


def run_case(binary, db, previous, report, source=None):
    negative = source is None
    name, record = ('zero', 4) if negative else ('recording', 3)
    audit = report[name] = {}
    folder = db.parent / (name + '-input')
    folder.mkdir()
    iq = folder / 'File_L2C.dat'
    if negative:
        # A sparse file reads as zeros over the entire positive test interval.
        with iq.open('xb') as f:
            f.truncate(report['recording']['metrics']['samples'] * 2)
    else:
        shutil.copyfile(source, iq)
    audit.update(iq=str(iq), sha256=digest(iq), bytes=iq.stat().st_size)
    if not negative:
        require(audit['sha256'] == report['inputs'][str(source)], 'IQ copy mismatch')
    first, saved = exercise(binary, db, name + '-process', record, previous, audit, iq)
    epochs = inspect_record(db, record, iq, first, negative, audit)
    require(digest(iq) == audit['sha256'], 'Input changed')
    offline = folder.with_name(name + '-offline')
    folder.rename(offline)
    require(not folder.exists(), 'Recording directory still accessible')
    audit.update(offline_input=str(offline / iq.name), source_absent_at_restart=True)
    second, _ = exercise(binary, db, name + '-restart', record, saved, audit)
    require(not iq.exists() and first.read_bytes() == second.read_bytes(), f'{name}: offline export mismatch')
    before, after = (audit[name + suffix]['labels'] for suffix in ('-process', '-restart'))
    require(before == after and before.get('cursor-time') and 'l2c-status' in before, f'{name}: changed replay')
    check_view(after, epochs[-1])
    if not negative and not epochs[-1]['velocity']:
        steps = next(i for i, epoch in enumerate(reversed(epochs)) if epoch['velocity'])
        events = [tap(.35, f'record-{record}'), dict(t=.65, type='mark', name='loaded', key='l2c-diagnostics', wait_s=45),
                  tap(1.2, 'l2c-last'), *(tap(1.8+i*.12, 'l2c-prev') for i in range(steps))]
        detail = audit['velocity_replay'] = dict(steps_back=steps)
        labels = desktop(binary, db, 'velocity-replay', events, detail)
        check_view(labels, epochs[-1-steps])
        require(record_hashes(db) == saved, 'Velocity replay changed records')
    audit.update(byte_identical=True, passed=True)
    return saved


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--iq', type=Path, default=old['IQ'])
    args = parser.parse_args()
    binary, iq = args.binary.resolve(strict=True), args.iq.resolve(strict=True)
    require(sys.platform == 'darwin' and binary.is_file() and os.access(binary, os.X_OK), 'Need macOS Rune binary')
    out = new_output(args.out, QA)
    report = dict(passed=False, argv=sys.argv, platform=platform.platform(), python=sys.version, started=time.time())
    try:
        report['binary'] = identity(binary)
        report['workspace_at_test'] = dict(head=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT,
                                                                       text=True).strip(),
                                           status=subprocess.check_output(['git', '--no-optional-locks', 'status',
                                                                           '--short'], cwd=ROOT, text=True).splitlines())
        require(iq.is_file() and iq.stat().st_size > 0 and iq.stat().st_size % 2 == 0, 'Need complete Int8 IQ pairs')
        inputs = [iq, HERE, REPLAY, ROOT / 'Cargo.lock', MIXED, old['L1'], old['DEMO'], old['BASE'], old['CM']]
        report['inputs'] = {str(p): digest(p) for p in inputs}
        if iq == old['IQ'].resolve():
            require(report['inputs'][str(iq)] == old['FIXTURES'][old['IQ']], 'Default LabSat recording changed')
        db = legacy(binary, out, report)
        saved = run_case(binary, db, report['original'], report, iq)
        saved = run_case(binary, db, saved, report)
        _, path, _, _ = old['launch'](binary, db, 'return-l1', [tap(.25, 'record-1'), tap(.8, 'last-epoch'),
                                       tap(1.35, 'view-observations')], old['records'](db), report,
                                       export_key='export', wait_for_selection=True)
        require(path.read_bytes() == old['BASE'].read_bytes() and record_hashes(db) == saved,
                'Legacy L1 export or saved records changed')
        require(all(digest(p) == report['inputs'][str(p)] for p in inputs), 'Input or fixture changed')
        report['passed'] = True
    except Exception as error:
        report['error'] = repr(error)
        raise
    finally:
        try:
            report['binary_after'] = identity(binary)
            require(report.get('binary') == report['binary_after'], 'Binary changed during acceptance')
        except Exception as error:
            report.update(passed=False, identity_error=repr(error))
            raise
        finally:
            report['finished'] = time.time()
            save(out / 'summary.json', report)
            print(out / 'summary.json', flush=True)


if __name__ == '__main__':
    main()
