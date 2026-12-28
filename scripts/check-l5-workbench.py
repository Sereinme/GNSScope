"""Native GNSScope L5 acceptance with a private library and retained evidence.

Python 3.9+, standard library only. Supply --binary, --iq and a new --out.
The default profile expects the complete LabSat4 File_L5.dat and File_L2C.dat
(sibling or explicit --l2c-iq). Add --l1-iq for a third live run and --reference
for independent Q5_28.csv and I5_cnav.csv. Use --healthy alone with a complete
healthy synthetic L5 Int8 recording to require actual fixes instead of rejection.
Use --policy research or --policy l1_reference to check the same LabSat L5
recording against a new strict run, including presets and a reproducible report.
Rune drives the desktop controls and supplies scripted file dialog responses.
"""

import argparse
import csv
import hashlib
import json
import math
import os
import re
import shutil
import sqlite3
import struct
import subprocess
import sys
import time
import traceback
from collections import Counter, defaultdict
from contextlib import closing
from datetime import datetime, timedelta
from pathlib import Path

from qa_common import checkpointed, digest as sha, fresh_directory, require as check

FS = 30_690_000
STEP = FS // 5
SPAN = 3 * FS
SAMPLES = 1_840_250_880
NH = {3: 17, 10: 9, 25: 18, 26: 1, 28: 3, 32: 2}
SIZE = (1800, 1100)


def save(path, obj):
    with path.open('x', encoding='utf-8') as f:
        json.dump(obj, f, indent=2, ensure_ascii=False, allow_nan=False, default=str)
        f.write('\n')


def table(db):
    checkpointed(db)
    with closing(sqlite3.connect(db.as_uri()+'?mode=ro&immutable=1', uri=True)) as conn:
        conn.row_factory = sqlite3.Row
        return {r['id']: dict(r) for r in conn.execute('SELECT * FROM analysis_runs ORDER BY id')}


def hashes(db):
    return {i: {k: hashlib.sha256((type(v).__name__+'\0'+str(v)).encode()).hexdigest()
                for k, v in row.items()} for i, row in table(db).items()}


def read_csv(path):
    with path.open(newline='', encoding='utf-8') as f:
        reader = csv.DictReader(f)
        check(reader.fieldnames and len(set(reader.fieldnames)) == len(reader.fieldnames), f'Bad header {path}')
        return list(reader)


def wait(key):
    return dict(type='mark', key=key, wait_s=600)


def dialog(path):
    return dict(type='file-dialog', path=str(path))


def shot(label):
    return (label,)


def timeline(actions, close):
    t, events, points = .3, [], {}
    for action in actions:
        if isinstance(action, tuple):
            points[action[0]] = round(t, 3)
            t += .12
            continue
        event = dict(type='tap', key=action, wait_s=30) if isinstance(action, str) else dict(action)
        if event.get('type') == 'mark':
            event['name'] = f'ready-{len(events)}'
        events.append(dict(t=round(t, 3), **event))
        t += .16 if action == 'l2c-next' else .48
    events.append(dict(t=round(t, 3), type='move', x=4, y=46))
    if close:
        events.append(dict(t=round(t+.4, 3), close_request=True))
    points['final'] = round(t+.9, 3)
    return events, points


def screen(tree):
    return {e['key']: e for e in tree['elements'] if e.get('key')}


def labels(tree):
    return {k: v.get('text') for k, v in screen(tree).items()}


def reveal_setting(tree, key):
    """Position a field using the actual draft viewport and section layout."""
    controls = screen(tree)
    x, y, w, h = controls['draft-scroll']['rect']
    return dict(type='scroll', x=x+w/2, y=y+h/2, dy=y+16-controls[key]['rect'][1])


class Desktop:
    def __init__(self, root, binary, report):
        root.mkdir()
        self.db = root/'runs.sqlite3'
        self.root, self.binary = root, binary
        self.audit = report.setdefault('launches', {})
        self.saved = {}

    def run(self, name, actions, settings=False, close=True, realtime=False, size=SIZE):
        folder = self.root/name
        folder.mkdir()
        print(folder, flush=True)
        events, points = timeline(actions, close)
        save(folder/'script.json', events)
        save(folder/'times.json', points)
        home = folder/'home'
        home.mkdir()
        (folder/'tmp').mkdir()
        env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(folder/'tmp'),
                   XDG_CONFIG_HOME=str(home/'config'), XDG_DATA_HOME=str(home/'data'),
                   XDG_CACHE_HOME=str(home/'cache'), PATH='/usr/bin:/bin', LC_ALL='C',
                   GNSSCOPE_RUNE_LIBRARY=str(self.db), RUNE_OPEN_INACTIVE='1', RAYON_NUM_THREADS='4',
                   GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1')
        cmd = [str(self.binary), '--size', '%dx%d' % size, '--scale', '1', '--chrome', '--script', 'script.json',
               '--at', str(points['final']), '--tree', 'tree.json', '--snap', 'screen.png']
        if len(points)>1:
            cmd += ['--tree-at', ','.join(map(str, list(points.values())[:-1]))]
        if settings:
            cmd += ['--window', 'settings']
        if realtime:
            cmd.append('--realtime')
        save(folder/'command.json', dict(argv=cmd, cwd=folder, env=env))
        audit = self.audit[f'{self.root.name}/{name}'] = dict(warnings={}, binary_before=sha(self.binary))
        start = time.monotonic()
        try:
            with (folder/'native.log').open('x') as f:
                result = subprocess.run(cmd, env=env, cwd=folder, stdout=f, stderr=f, timeout=900)
                audit['exit'] = result.returncode
        finally:
            audit.update(seconds=time.monotonic()-start, binary_after=sha(self.binary))
            log = (folder/'native.log').read_text(errors='replace')
            audit['native'] = [s for s in log.splitlines() if re.search('warn|error|overlapping elements', s, re.I)]
            check(audit['binary_before']==audit['binary_after'], 'Binary changed during launch')
        check(result.returncode==0, f'{name} failed: {log[-600:]}')
        trees = {}
        for i, key in enumerate(points):
            file = folder/('tree.json' if key=='final' else f'tree.{i}.json')
            tree = trees[key] = json.loads(file.read_text())
            audit['warnings'][key] = tree['warnings']
            check(tree['viewport']==list(size) and tree['scale']==1, f'Wrong viewport {name}')
        check(not any(audit['warnings'].values()), f'{name}: {audit["warnings"]}')
        check(re.findall(r'(\d+) overlapping elements', log)==['0'], f'Chrome overlap or missing report {name}')
        png = folder/'screen.png'
        check(png.stat().st_size>10000 and png.read_bytes()[:8]==b'\x89PNG\r\n\x1a\n', 'Missing screenshot')
        audit['screenshot_sha256'] = sha(png)
        now = hashes(self.db)
        check(all(now.get(i)==r for i,r in self.saved.items()), f'{name} modified a previous run')
        self.saved = now
        return trees


def draft(iq, band, policy='strict'):
    actions = ['new-analysis', 'choose-data', dialog(iq)]
    if band in ('l2c', 'l5') and not iq.with_suffix('.ini').is_file():
        actions.append('signal-' + band)
    if band!='l1':
        actions.append(wait(band+'-configuration'))
    if band == 'l5' and policy != 'strict':
        actions += [shot('default'), 'l5-policy', 'l5-policy-' + policy.replace('_', '-')]
    return actions + [shot('configuration'), 'start-analysis']


def check_policy(tree, policy, zh=False, editing=False):
    s = labels(tree)
    name = {'strict': ('Strict', '严格'), 'research': ('Research', '研究'),
            'l1_reference': ('L1 reference', 'L1 参考')}[policy][zh]
    if editing:
        check(s['l5-policy-value'] == name and 'l5-policy-menu' not in s, f'Wrong health dropdown for {policy}')
        check(('l5-research-warning' in s) == (policy != 'strict') and 'l5-policy' in s,
              f'Wrong draft warning for {policy}')
        description = s['l5-policy-description']
    else:
        check('l5-policy' not in s, 'Editable health policy in replay')
        description = s['l5-result-policy']
        if 'l5-policy-description' in s:
            check('snapshot-l5-policy' in s and s['l5-policy-description'] == description,
                  'Result and settings policies differ')
    check(description.startswith(name) and (policy == 'strict' or
          ('仅供研究' if zh else 'Research only') in description), f'Wrong policy {description}')


def create(app, iq, band, rid, policy='strict'):
    # The title already identifies a finished job while its archive is still loading.
    actions = draft(iq, band, policy) + [wait(f'record-{rid}'), f'record-{rid}', wait(f'replay-view-{rid}')]
    if band != 'l1':
        actions += [wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', dialog(app.root/band/'epochs.csv')]
    trees = app.run(band, actions)
    row = table(app.db)[rid]
    cfg = json.loads(row['settings'])
    if band == 'l5':
        check_policy(trees.get('default', trees['configuration']), 'strict', editing=True)
        check_policy(trees['configuration'], policy, editing=True)
        check(cfg.get('l5_health_policy', 'strict') == policy, 'Run settings lost the L5 policy')
    check(row['outcome']=='Complete' and row['snapshot'] and row['samples']*2==iq.stat().st_size,
          f'{band} incomplete: {row["outcome"]} {row["samples"]} {row["message"]}')
    check(json.loads(row['source'])['File']==dict(path=str(iq), format='Int8'), 'Unexpected source')
    check(cfg.get('signal','GPS-L1CA')=={'l1':'GPS-L1CA','l5':'GPS-L5','l2c':'GPS-L2C'}[band]
          and cfg['sample_rate_hz']==(FS if band=='l5' else 10_230_000)
          and cfg['intermediate_frequency_hz']==0, f'{band} wrong settings')
    if band != 'l1':
        expected = (5000, 500, 3.4, 5000) if band == 'l5' else (5000, 25, 15, 11520)
        check(cfg['has_cnav_search'] and cfg['pvt_output_rate_ms'] == 200 and
              (cfg['doppler_max_hz'], cfg['doppler_step_hz'], cfg['acquisition_threshold'],
               cfg['cold_interval_ms']) == expected, f'{band} wrong search defaults')
    check(labels(trees['final'])['run-status']=='Replay · Complete', f'{band} did not finish replay')
    return json.loads(row['snapshot']), trees['final']


def configured_search(app, recording, band):
    """Use the same first epoch for each search and compare confirmed channels."""
    l5 = band == 'l5'
    sample = app.root / recording.name
    count = (FS if l5 else 10_230_000) // 5
    with recording.open('rb') as source:
        sample.write_bytes(source.read(count * 2))
    fields = ('doppler-max', 'threshold', 'cold-interval-ms')
    defaults = (5000, 3.4, 5000) if l5 else (5000, 15, 11520)
    custom = (500, 60, 2000) if l5 else (500, 100, 1600)
    runs = {}
    for rid, (name, values) in enumerate([
            ('default', defaults), ('range', (500, *defaults[1:])),
            ('threshold', (5000, custom[1], defaults[2])), ('custom', custom), ('again', custom)], 1):
        if name == 'again':
            actions = ['record-4', wait('replay-view-4'), 'rerun']
        else:
            actions = draft(sample, band)[:-2]
            for field, value, default in zip(fields, values, defaults):
                if value != default:
                    actions += ['config-' + field, dict(type='key', name='a', cmd=True),
                                dict(type='type', text=str(value))]
            actions += ['start-analysis']
        actions += [wait(f'record-{rid}'), f'record-{rid}', wait(f'replay-view-{rid}'), wait('l2c-diagnostics')]
        if name == 'custom':
            actions += [shot('saved'), 'copy-config']
        trees = app.run(name, actions)
        saved = screen(trees.get('saved', trees['final']))
        for field, value in zip(fields, values):
            check('snapshot-' + field in saved and 'config-' + field not in saved, 'Editable history')
            if name == 'custom':
                check(labels(trees['final'])['config-' + field] == str(value), f'Copy lost {field}')
        row = table(app.db)[rid]
        cfg = json.loads(row['settings'])
        check(row['outcome'] == 'Complete' and row['samples'] == count and cfg['has_cnav_search']
              and (cfg['doppler_max_hz'], cfg['acquisition_threshold'], cfg['cold_interval_ms']) == values,
              f'{band} {name} settings do not match draft')
        epoch, = json.loads(row['snapshot'])['l2c']['epochs']
        check(epoch['sample'] == count, 'Publication time changed')
        runs[name] = sorted(c['prn'] for c in epoch['channels'])
    for name in ('range', 'threshold'):
        check(28 in runs[name] and set(runs[name]) < set(runs['default']), (band, runs))
    check(runs['custom'] == runs['again'] == [28], (band, runs))
    return runs


def crc64(data):
    # Non-reflected CRC-64/ECMA-182 for V02 archive seals and segment entries.
    mask = (1 << 64)-1
    if not hasattr(crc64, 'lookup'):
        crc64.lookup = []
        for i in range(256):
            x = i << 56
            for _ in range(8):
                x = ((x << 1) & mask) ^ (0x42F0E1EBA9EA3693 if x >> 63 else 0)
            crc64.lookup.append(x)
    crc = 0
    for byte in data:
        crc = ((crc << 8) & mask) ^ crc64.lookup[(crc >> 56) ^ byte]
    return crc


def blocks(folder, samples):
    seal = (folder/'complete').read_bytes()
    magic, span, end, size = struct.unpack('<8sQQQ', seal[:32])
    v2 = magic==b'GNSL5V02'
    check((v2 or magic==b'GNSL5V01') and len(seal)==(48 if v2 else 32), f'Bad seal {folder}')
    check((span,end,size)==(SPAN,samples,(folder/'records').stat().st_size), f'Bad archive size {folder}')
    if v2:
        nonce, checksum = struct.unpack('<QQ', seal[32:])
        check(crc64(seal[:40])==checksum, f'Bad seal CRC {folder}')
    index = (folder/'offsets').read_bytes()
    count = (samples+span-1)//span
    check(len(index)==count*(48 if v2 else 8), f'Wrong index length {folder}')
    with (folder/'records').open('rb') as f:
        for i in range(count):
            lo = f.tell()
            first, last = min(i*span+STEP,samples), min((i+1)*span,samples)
            if v2:
                entry = index[i*48:(i+1)*48]
                begin, stop, a, b, crc, tag = struct.unpack('<6Q', entry)
                check((begin,a,b)==(lo,first,last) and crc64(struct.pack('<3Q',nonce,span,i)+entry[:40])==tag,
                      f'Bad index entry {folder} {i}')
            else:
                stop = struct.unpack_from('<Q',index,i*8)[0]
            check(lo<stop<=size, f'Invalid offset {i}')
            buf = f.read(stop-lo)
            if v2:
                check(crc64(buf)==crc, f'Segment CRC {folder} {i}')
            pos = 0
            for start in range(i*span,last,STEP):
                t,n = struct.unpack_from('<QQ',buf,pos)
                pos += 16
                check(t==min(start+STEP,last) and 0<n<=len(buf)-pos, f'Invalid publication {t} in segment {i}')
                yield t,buf[pos:pos+n]
                pos += n
            check(pos==len(buf), f'Unindexed data in segment {i}')
        check(f.tell()==size, 'Trailing archive data')


def frame(row):
    t,_,prn,start,mt,tow,bits = row
    check(len(bits)==300 and set(bits)<={'0','1'} and bits.startswith('10001011'), 'Invalid CNAV bits')
    crc = int(bits,2)
    while crc.bit_length()>24:
        crc ^= 0x1864CFB << (crc.bit_length()-25)
    check(crc==0 and int(bits[8:14],2)==int(prn) and int(bits[14:20],2)==int(mt)
          and int(bits[20:37],2)*6==int(tow), f'CNAV CRC or header mismatch {prn} {tow}')
    return dict(prn=int(prn), start=float(start), published=int(t), type=int(mt), next_tow_s=int(tow), bits=bits,
                start_segment=int(float(start)//SPAN), published_segment=(int(t)-1)//SPAN)


def archive(app, snap, healthy, reference, report, policy='strict'):
    data, n = snap['l2c'], snap['samples']
    check(data['l5'] and isinstance(data['archive_id'],int), 'No indexed L5 snapshot')
    folder = Path(f"{app.db}.l5-{data['archive_id']}")
    report['archive'] = dict(folder=folder, version=(folder/'complete').read_bytes()[:8].decode(),
                             files={str(p.relative_to(folder)):sha(p) for p in folder.rglob('*') if p.is_file()})
    epochs, frames, prompts = [], defaultdict(list), defaultdict(list)
    symbols, locks, counts = Counter(), Counter(), Counter()
    for t,payload in blocks(folder,n):
        rows = list(csv.reader(payload.decode().splitlines()))
        check(rows[0][1]=='epoch' and all(int(r[0])==t for r in rows), f'Event timestamp {t}')
        for r in rows:
            kind = r[1]
            counts[kind] += 1
            if kind in ('lock','prompt','symbol','frame'):
                prn = int(r[2])
                if kind=='lock':
                    locks[prn] += 1
                elif kind=='symbol':
                    symbols[prn] += 1
                elif kind=='prompt':
                    prompts[prn].append(float(r[4]))
                else:
                    frames[prn].append(frame(r))
        epochs.append((t,rows[0], [r for r in rows if r[1]=='channel'], symbols.copy(),
                       {p:len(v) for p,v in frames.items()}))
    decoded = []
    for i,(t,payload) in enumerate(blocks(folder/'epochs',n)):
        e = json.loads(payload)
        check(e['l5_health_policy'] == policy, f'Wrong policy at {t}')
        when,header,channels,sy,fr = epochs[i]
        check(when==t==e['sample']==e['processed_samples'] and len(channels)==len(e['channels'])==int(header[2])
              and (header[3]=='true')==(e['solution'] is not None), f'Archive disagreement at {t}')
        for c,r in zip(e['channels'],channels):
            prn,pilot = c['prn'],c['pilot']
            code = c['transmit_time'] or [None,None]
            values = [prn,c['segment'],c['symbol_sample'],pilot['nh20'],c['cn0_dbhz'],c['doppler_hz'],
                      pilot['symbols'],c['frames'],pilot['healthy'],c['ephemeris'],*code,c['pseudorange_m']]
            check(r[2:]==[cell(x) for x in values], f'Channel event mismatch at {t}, PRN {prn}')
            if not healthy:
                check(pilot['nh20']==NH[prn] and pilot['symbols']==sy[prn] and c['frames']==fr.get(prn,0),
                      f'Channel counters at {t} G{prn:02}')
                last = frames[prn][c['frames']-1] if c['frames'] else None
                check((c['message_type'],c['next_tow_s'],number(c['frame_start_sample'])) ==
                      ((last['type'],last['next_tow_s'],last['start']) if last else (None,None,None)),
                      f'Last frame mismatch at {t} G{prn:02}')
                received = t >= 134*STEP
                eligible = received and policy != 'strict'
                used = eligible and prn != 10
                check(pilot['healthy'] is (False if received else None)
                      and pilot.get('l1_healthy') is (True if received else None)
                      and c['ephemeris'] is eligible and c['used'] is used
                      and all((c.get(k) is not None) == eligible for k in ('pseudorange_m','toe_s'))
                      and all((c.get(k) is not None) == used for k in ('sigma_m','residual_m','residual_mps')),
                      f'Invalid health/ranging at {t} G{prn:02}')
        if not healthy:
            fix = policy != 'strict' and t >= 134*STEP
            check([c['prn'] for c in e['channels']]==list(NH) and all((e[k] is not None) == fix for k in
                  ('gps_time','solution','velocity','receiver_time')), f'Unexpected fix/time/channel at {t}')
        decoded.append(e)
    check(len(decoded)==len(epochs) and data['epochs']==decoded[-1:], 'SQLite tail differs from sidecar')
    save(app.root/'frames.json', dict(frames))
    report['events'] = dict(counts=counts, locks=locks, symbols=symbols, prompts={p:len(v) for p,v in prompts.items()},
                            frames={p:len(v) for p,v in frames.items()}, epochs=len(decoded))
    fixes = [e for e in decoded if e['solution'] is not None]
    report['observed_l5_fixes'] = len(fixes)
    if healthy:
        check(fixes and counts['fix']==len(fixes), 'Healthy IQ produced no verified fix')
        for e in fixes:
            used = [c for c in e['channels'] if c['used']]
            check(e['status']=='fix' and e['gps_time'] and len(used)==e['solution']['n_sats']>=4
                  and all(c['pilot']['healthy'] is True and c['ephemeris'] and float(c['pseudorange_m'])>0
                          and math.isfinite(float(c['residual_m'])) for c in used), 'Invalid healthy fix')
            check(6e6<math.hypot(*map(float,e['solution']['ecef']))<7e6, 'Non-terrestrial ECEF')
        report['healthy_fixes'] = len(fixes)
    else:
        check(len(fixes)==counts['fix']==(0 if policy=='strict' else 167) and n==SAMPLES
              and len(decoded)==300 and counts['frame']==54 and not counts['loss']
              and locks==Counter({p:1 for p in NH}) and set(prompts)==set(symbols)==set(frames)==set(NH), 'Wrong six-star run')
        for prn,group in frames.items():
            check(len(prompts[prn])==2998 and symbols[prn]==5995 and len(group)==9 and
                  [f['next_tow_s'] for f in group]==list(range(116388,116437,6)) and
                  [f['bits'][51:54] for f in group if f['type']==10]==['001','001'] and
                  all(f['start_segment']<f['published_segment'] for f in group), f'CNAV continuity G{prn:02}')
        check([f['type'] for f in frames[28]]==[11,30,33,10,11,30,33,10,11], 'G28 message order')
        if reference:
            ref = read_csv(reference/'I5_cnav.csv')
            q = read_csv(reference/'Q5_28.csv')
            check(len(ref)==9 and len(q)==2998 and all(all(str(f[k])==r[k] for k in
                  ('prn','bits','type','next_tow_s')) for f,r in zip(frames[28],ref)), 'Independent G28 CNAV mismatch')
            delta = [abs(x-float(r['sample'])) for x,r in zip(prompts[28],q)]
            check(all(d<1 for d in delta), 'G28 timing differs by at least one sample')
            report['reference'] = dict(bits=2700, max_samples=max(delta), mean_samples=math.fsum(delta)/len(delta))
    return decoded,folder


def number(x):
    return None if x is None else float(x)


def cell(x):
    return '' if x is None else str(x).lower() if isinstance(x,bool) else str(x)


def expected_row(i, e, c, l5):
    pos, vel = e['solution'] or {}, e['velocity'] or {}
    gps, rx, tx = e['gps_time'] or (None,None), e['receiver_time'] or (None,None), c.get('transmit_time') or (None,None)
    row = dict(signal='GPS-L5' if l5 else 'GPS-L2C', epoch=i, sample=e['sample'], processed_samples=e['processed_samples'],
               status=e['status'], gps_week=gps[0], gps_sow=gps[1], receiver_week=rx[0], receiver_sow=rx[1],
               clock_drift_sps=vel.get('clock_drift_sps'))
    for vector, names in [(pos.get('lla_deg_m'),'lat_deg lon_deg height_m'),(pos.get('ecef'),'x_m y_m z_m'),
                          (vel.get('ecef_mps'),'vx_mps vy_mps vz_mps'),(vel.get('enu_mps'),'east_mps north_mps up_mps')]:
        row.update(zip(names.split(),vector or [None]*3))
    for key in 'clock_bias_s n_sats gdop pdop hdop vdop residual_rms_m'.split():
        row[key] = pos.get(key)
    row['tdop'] = math.sqrt(float(pos['gdop'])**2-float(pos['pdop'])**2) if pos else None
    for key in ('prn frames message_type ephemeris pseudorange_m doppler_hz cn0_dbhz used residual_m next_tow_s '
                'week toe_s jitter_chips residual_mps segment symbol_sample frame_start_sample sigma_m').split():
        row[key] = c.get(key)
    if l5:
        pilot = c.get('pilot') or {}
        health = pilot.get('healthy')
        policy = e.get('l5_health_policy', 'strict')
        if 'l5_health_policy' in e:
            row.update(l1_healthy=pilot.get('l1_healthy'), l5_health_policy=policy, research_only=policy!='strict')
        reason = ('no_lock' if not c else 'awaiting_mt10' if health is None
                  else 'unhealthy_mt10' if policy == 'strict' and health is False
                  else 'unhealthy_l1_mt10' if policy == 'l1_reference' and not pilot['l1_healthy']
                  else 'missing_or_stale_cei' if not c['ephemeris'] else 'quality_or_time' if c['pseudorange_m'] is None
                  else 'available')
        row.update(code_week=tx[0],code_sow=tx[1],q5_locked=True if c else None,i5_symbols=pilot.get('symbols'),
                   nh20_at_prompt=pilot.get('nh20'),q5_coherence=pilot.get('coherence'),i5_soft=c.get('soft'),
                   l5_healthy=health,elapsed_s=e['sample']/FS,archive_segment=(e['sample']-1)//SPAN,range_status=reason)
    else:
        row.update(tx_week=tx[0],tx_sow=tx[1])
        row.update({k:c.get(k) for k in ('cm_locked','cl_locked','cl_phase','ratio','soft')})
    return row


def verify_csv(path, epochs, l5, healthy=False):
    rows = read_csv(path)
    wanted = sum(max(len(e['channels']),1) for e in epochs)
    check(len(rows)==wanted>0, f'{path} has {len(rows)} rows instead of {wanted}')
    it = iter(rows)
    for i,e in enumerate(epochs,1):
        for c in e['channels'] or [{}]:
            r = next(it)
            want = expected_row(i,e,c,l5)
            check(r.keys()==want.keys(), f'{path}: unexpected columns {r.keys() ^ want.keys()}')
            for k,v in want.items():
                ok = r[k]==cell(v)
                if isinstance(v,float):
                    ok = bool(r[k]) and (float(r[k])==v or (k=='tdop' and math.isclose(float(r[k]),v,rel_tol=1e-14)))
                check(ok, f'{path} epoch {i} PRN {c.get("prn")} {k}: {r[k]!r} expected {cell(v)!r}')
    reasons = Counter(r.get('range_status', r['status']) for r in rows)
    if l5 and not healthy:
        strict = epochs[0].get('l5_health_policy', 'strict') == 'strict'
        check(reasons=={'awaiting_mt10':798, 'unhealthy_mt10' if strict else 'available':1002}, reasons)
        check(Counter(r['status'] for r in rows)=={'tracking':258,'cnav':540,'insufficient' if strict else 'fix':1002}, 'Status counts')
    return dict(rows=len(rows),sha256=sha(path),counts=reasons)


def view(tree, epochs, index, zh=False, l5=True):
    e, s = epochs[index], labels(tree)
    check(s['run-status']==('回放 · 已完成' if zh else 'Replay · Complete'), 'Expected completed replay')
    title = '历元' if zh else 'Epoch'
    check(s['receiver-status']==f'{title} {index+1} / {len(epochs)}' and
          s['cursor-time']==f"{e['sample']/(FS if l5 else 10230000):.3f} s", f'Wrong cursor {s["receiver-status"]}')
    if l5:
        check_policy(tree, e.get('l5_health_policy', 'strict'), zh)
        count = sum(c['pseudorange_m'] is not None for c in e['channels'])
        check(s['l5-ranges'] == (str(count) if e['channels'] else '—'), 'Wrong qualified range count')
    unhealthy = (l5 and e.get('l5_health_policy', 'strict') == 'strict' and e['channels']
                 and all(c['pilot']['healthy'] is False for c in e['channels']))
    states = {'tracking':('Tracking','跟踪中'), 'cnav':('Decoding CNAV','解码 CNAV'), 'fix':('Position fix','已定位'),
              'insufficient':('Too few observations','观测量不足'), 'rejected':('Solution rejected','解未通过质量检查')}
    status = ('MT10 · All L5 signals unhealthy','MT10 · 全部 L5 信号不健康') if unhealthy else states[e['status']]
    check(s['l2c-status']==status[zh], f'Wrong health / status {s["l2c-status"]}')
    for key in ('position','velocity','ecef','clock','time','utc','quality','dop'):
        available = e['velocity'] if key=='velocity' else e['solution']
        check((s['l2c-'+key]!='—')==bool(available), f'Unexpected {key} epoch {index+1}')
    if e['solution']:
        # All CNAV fixtures here are after the 2017 leap second.
        week, seconds = e['gps_time']
        stamp = datetime(1980, 1, 6) + timedelta(weeks=week, milliseconds=round(float(seconds)*1000), seconds=-18)
        check(s['l2c-utc'] == stamp.isoformat(' ', timespec='milliseconds'), 'UTC display differs from corrected GPS time')
        a,b,h = map(float,e['solution']['lla_deg_m'])
        check(s['l2c-position']==f'{a:.8f}°   {b:.8f}°   {h:.3f} m', 'Position display differs from fix')
    def flag(v):
        return '—' if v is None else (('否','是') if zh else ('No','Yes'))[v]
    def fmt(x,d):
        return '—' if x is None else f'{float(x):.{d}f}'
    for c in e['channels']:
        prn = f"G{c['prn']:02}"
        if l5:
            p = c['pilot']
            a,b,health = f"✓ · {p['nh20']}", str(p['symbols']), p['healthy']
        else:
            a,b,health = ('Unlocked','Locked')[c['cm_locked']], ('Unlocked','Locked')[c['cl_locked']], c['ephemeris']
        want = [prn,a,b,f"{c['frames']} / {c['message_type'] if c['message_type'] is not None else '—'}",flag(health),
                fmt(c['pseudorange_m'],3),fmt(c['doppler_hz'],2),fmt(c['cn0_dbhz'],1),flag(c['used']),fmt(c['residual_m'],3)]
        if l5 and 'l5_health_policy' in e:
            want[4] += ' / ' + flag(p.get('l1_healthy'))
        actual = [v['text'] for v in tree['elements'] if v.get('text') and 'l2c-'+prn.lower() in v['path'].split('/')]
        check(actual==want, f'Epoch {index+1} {prn}: {actual} expected {want}')


def replay(app, epochs, healthy, report):
    ready = [wait('current-run-1'), wait('l2c-diagnostics')]
    end = len(epochs)-1
    actions = [*ready, shot('restored'), 'l2c-first', shot('first')]
    checkpoints = dict(restored=end, first=0)
    for n in range(2,min(44,len(epochs))+1):
        actions.append('l2c-next')
        if n in (15,16,43,44):
            actions.append(shot(str(n)))
            checkpoints[str(n)] = n-1
    if end:
        actions += ['l2c-last','l2c-prev',shot('penultimate')]
        checkpoints['penultimate'] = end-1
    path = app.root/'replay/epochs.csv'
    trees = app.run('replay',actions+['l2c-last','l2c-export',dialog(path)])
    for name,i in dict(checkpoints, final=end).items():
        view(trees[name],epochs,i)
    check(sha(path)==sha(app.root/'l5/epochs.csv'), 'Replay changed exported bytes')
    report['replay'] = dict(sha256=sha(path), epochs={k:v+1 for k,v in checkpoints.items()})
    if not healthy:
        for n,symbols in [(15,297),(16,317),(44,877)]:
            c = next(c for c in epochs[n-1]['channels'] if c['prn']==28)
            check(c['pilot']['symbols']==symbols, f'G28 symbols at epoch {n}')
    app.run('chinese',['language-zh','settings-appearance','scheme-light'],True)
    view(app.run('zh',ready)['final'],epochs,end,zh=True)
    app.run('restore-english',['language-en','settings-appearance','scheme-dark'],True)


def research_preset(app, policy):
    path = app.root/'preset/l5.json'
    trees = app.run('preset', [wait('current-run-1'), wait('l2c-diagnostics'), 'copy-config', shot('copy'),
                              'save-settings', dialog(path), 'new-analysis', shot('blank'), 'signal-l5', shot('fresh'),
                              'load-settings', dialog(path)])
    blank = screen(trees['blank'])
    check('resume-draft' in blank and 'draft-filename' not in blank and not blank['start-analysis']['focusable'],
          'Fresh analysis reused a research recording or discarded the unfinished copy')
    for name in ('copy', 'fresh', 'final'):
        check_policy(trees[name], 'strict' if name == 'fresh' else policy, editing=True)
    preset = json.loads(path.read_text())
    check(preset['version'] == 5 and preset['receiver']['l5_health_policy'] == policy, 'Wrong preset version')


def policy_comparison(app, iq, policy):
    """Process the same input again in Strict and rebuild the two-run report from history."""
    tree = app.run('strict', draft(iq, 'l5') + [wait('record-2'), 'record-2', wait('replay-view-2'),
                                               wait('l2c-diagnostics'), 'l2c-last'])
    check_policy(tree['configuration'], 'strict', editing=True)
    check_policy(tree['final'], 'strict')
    report = app.root/'policies/report.html'
    tree = app.run('policies', [wait('current-run-2'), 'experiments-toggle', wait('experiments-search'),
                               'experiments-run-2', 'experiments-run-1', wait('experiments-prn-28'),
                               'experiments-report-export', dialog(report), wait('paper-status')])['final']
    title = 'Research' if policy == 'research' else 'L1 reference'
    check(any(e.get('text', '').strip() == f'L5 health  Strict → {title}' for e in tree['elements']),
          'Missing health policy difference')
    html = report.read_text(encoding='utf-8')
    data = json.loads(html.split('id="gnsscope-results">', 1)[1].split('</script>', 1)[0])
    strict, study = data['runs']
    # No PVT attempt in Strict. Comparisons leave its fix statistics unavailable.
    check(strict['id'] == 2 and study['id'] == 1 and strict['epochs'] == study['epochs'] == 300 and
          strict['statistics']['fixes'] is None and study['statistics']['fixes'] == 167 and
          not strict.get('research_only') and study['research_only'] and
          study['l5_health_policy'] == study['settings']['l5_health_policy'] == policy and
          f'<p class="warning">#1 · {title}' in html and 'Research only' in html and
          f'[{policy} · research only]' in html, 'Incorrect policy or fix coverage in the report')
    rebuilt = report.with_name('rebuilt.html')
    subprocess.run([app.binary, '--recompute-report', report, rebuilt], check=True, timeout=120,
                   env=dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(app.db)))
    check(rebuilt.read_bytes() == report.read_bytes(), 'Recomputed L5 report differs')
    return dict(sha256=sha(report), fixes=[None, 167], recomputed=True)


def truth_check(epochs, path, report):
    truth = read_csv(path)
    check(len(truth)==len(epochs), 'Truth length mismatch')
    errors, bad = [], []
    for e,r in zip(epochs,truth):
        check(int(r['sample'])==e['sample'], 'Truth clock mismatch')
        p, v, g = e['solution'], e['velocity'], e['gps_time']
        ranges = sum(c['pseudorange_m'] is not None for c in e['channels'])
        actual = (ranges,p['n_sats'] if p else 0,bool(v),bool(g))
        expected = (int(r['qualified']),int(r['used']),bool(int(r['used'])),bool(int(r['used'])))
        if actual!=expected:
            bad.append(dict(sample=e['sample'], actual=actual, expected=expected))
        if p and v and g:
            position = math.dist(list(map(float,p['ecef'])),[float(r[k]) for k in 'xyz'])
            velocity = math.dist(list(map(float,v['ecef_mps'])),[float(r['v'+k]) for k in 'xyz'])
            ns = abs((g[0]-int(r['week']))*604800 + (float(g[1])-float(r['sow'])))*1e9
            errors.append([position,velocity,ns])
    maxima = [max(col) for col in zip(*errors)]
    report['truth'] = dict(path=path,sha256=sha(path),fixes=len(errors),mismatches=bad,
                           maximum_position_m_velocity_mps_time_ns=maxima)
    check(not bad and len(maxima)==3 and all(math.isfinite(x) and x<limit for x,limit in zip(maxima,[1,.2,5])),
          f'Invalid solution windows {bad[:2]}, maxima {maxima}')


def g28_observation(rid, e):
    """Extract a publication without carrying an old PVT into a new tracking epoch."""
    if rid == 3:
        t = e['telemetry']
        p = t.get('position')
        age = (p or {}).get('age_ms')
        attempt_age = t.get('pvt_age_ms')
        attempted = (age if attempt_age is None else attempt_age) == 0 and age in (None, 0)
        if not attempted:
            p = None
        gps = None
        if p and p.get('gps_week') is not None and p.get('gps_time') is not None:
            gps = [p['gps_week'], p['gps_time']]
        c = next((c for c in t['satellites'] if c['prn'] == 28), None)
        level = c['cn0'] if c and c['channel'] == 'Healthy' else None
        # L1 residuals are stored as f32, including when the JSON decimal is shorter.
        residuals = [struct.unpack('f', struct.pack('f', r['residual_m']))[0]
                     for r in t['residuals'] if p and r['prn'] == 28 and r['used'] and not r['excluded']]
        sample = e['start_sample']
    else:
        sample, p, gps = e['sample'], e['solution'], e['gps_time']
        channels = e['channels']
        c = next((c for c in channels if c['prn'] == 28), None)
        if rid == 1:
            # A code timestamp alone is neither a range nor a corrected receiver clock.
            qualified = {v['prn'] for v in channels if v['pilot']['healthy'] is True
                         and v['ephemeris'] and v['pseudorange_m'] is not None}
            attempted = len(qualified) >= 4
            locked = c and c.get('pilot') is not None
        else:
            attempted = sum(v['pseudorange_m'] is not None for v in channels) >= 4
            locked = c and c['cm_locked']
        check(attempted == (e['status'] in ('fix', 'rejected')) and bool(p) == (e['status'] == 'fix'),
              f'Inconsistent PVT eligibility in #{rid} at {sample}')
        level = c['cn0_dbhz'] if locked else None
        residuals = [float(c['residual_m'])] if p and c and c['used'] else []
    return sample, number(level), gps, p, attempted, residuals


def comparison_oracle(sources, start, end):
    """Derive expectations solely from the native snapshots and requested time window."""
    # This scenario always selects the independent L5 file first, with no truth input.
    # Elapsed offsets cannot pair positions, even when two publications have equal x.
    check(1 in sources and sources[1][-1]['sample'] == SAMPLES, 'Expected complete L5 baseline')
    values, evidence = {}, {}
    for rid, epochs in sources.items():
        hz = FS if rid == 1 else 10_230_000
        full = [g28_observation(rid, e) for e in epochs]
        selected = [v for v in full if start <= v[0]/hz <= end]
        attempts = sum(v[4] for v in selected)
        fixes = sum(v[3] is not None for v in selected)
        levels = [v[1] for v in selected if v[1] is not None]
        residuals = [r for v in selected for r in v[5]]
        total = sum(v[3] is not None for v in full)
        timed = sum(v[3] is not None and v[2] is not None for v in full)
        # Inline L1/L2C snapshots cover the entire file even when the plot is cropped.
        # Indexed L5 only supplies the selected publications to the comparison.
        complete = len(selected) == len(full)
        full_available = rid != 1 or complete
        stats = dict(id=rid, fixes=fixes if attempts else None, matched=None,
                     full_run_fixes=total if full_available else None,
                     full_run_timed_fixes=timed if full_available else None,
                     cn0_count=len(levels) if levels else None,
                     cn0_mean_dbhz=math.fsum(levels)/len(levels) if levels else None,
                     residual_count=len(residuals) if residuals else None,
                     residual_rms_m=math.sqrt(math.fsum(x*x for x in residuals)/len(residuals)) if residuals else None,
                     enu_3d_rms_m=[None]*4)
        evidence[rid] = dict(publications=len(selected), complete_window=complete, attempts=attempts,
                             observed_fixes=fixes, observed_full_run_fixes=total, observed_timed_fixes=timed,
                             shared_clock=False, expected=stats)
        values[rid] = [v[:4] for v in selected]
    return values, evidence


def check_statistics(stats, evidence):
    check(len(stats) == len(evidence), 'Missing report statistics')
    for stat, (rid, source) in zip(stats, evidence.items()):
        for field, expected in source['expected'].items():
            check(field in stat, f'G28 #{rid} missing {field}')
            actual = stat[field]
            if expected is None:
                ok = actual is None
            elif isinstance(expected, list):
                ok = actual == expected
            else:
                ok = type(actual) in (int, float) and math.isfinite(actual) and (
                    math.isclose(actual, expected, rel_tol=1e-14) if isinstance(expected, float) else actual == expected)
            check(ok, f'G28 #{rid} {field}: {actual!r}, expected {expected!r}')


def compare(app, sources, report):
    end = SAMPLES/FS
    expected, evidence = comparison_oracle(sources, 54, end)
    report['comparison_oracle'] = evidence
    check(len(expected[1])==31 and expected[1][-1][0]==SAMPLES and evidence[1]['observed_full_run_fixes']==0
          and evidence[1]['attempts']==0, 'Unexpected real L5 tail or PVT attempt')
    last = len(sources)
    enter = [wait(f'current-run-{last}'),'experiments-toggle',wait('experiments-search')]
    ready = wait('experiments-prn-28')
    actions = [*enter,'experiments-filter-l5',shot('filter'),'experiments-filter-all','experiments-run-1',
               'experiments-run-2',ready,shot('pair')]
    if last==3:
        actions += ['experiments-run-3',ready]
    for label,value in [('start','54'),('end','60')]:
        actions += ['experiments-'+label,dict(type='type',text=value,every=.04)]
    trees = app.run('interval',actions+['experiments-apply',ready,'experiments-prn-28',ready])
    check({k for k in labels(trees['filter']) if re.fullmatch('experiments-run-[0-9]+',k)}=={'experiments-run-1'},
          'L5 signal filter included another band')
    for name,count in [('pair',2),('final',last)]:
        s = labels(trees[name])
        controls = screen(trees[name])
        readout = controls['experiments-time-readout']
        check(not readout['focusable'] and not {'experiments-gps', 'experiments-elapsed', 'experiments-time'} & s.keys()
              and 'No shared clock' in s['l5-relative-only'] and
              {k for k in s if k.startswith('experiments-remove-')}=={f'experiments-remove-{i}' for i in range(1,count+1)},
              'Expected file-relative comparison only')
        for prefix in ['experiments-columns-{}', 'experiments-stat-{}-0', 'experiments-stat-{}-16']:
            levels = [controls[prefix.format(i)]['rect'][1] for i in range(1, count+1)]
            check(max(levels) - min(levels) < 1, f'Misaligned comparison rows {prefix}: {levels}')
    check(any(f'54.000000 – {end:.6f} s' in x.get('text','') for x in trees['final']['elements']), 'Wrong common interval')
    s = screen(trees['final'])
    x,y,w,h = s['experiments-scroll']['rect']
    key = 'experiments-plot-1-export'
    folder = app.root/'comparison'
    actions = [*enter,ready,dict(type='scroll',x=x+w/2,y=y+h/2,dy=y+h*.32-s[key]['rect'][1]),key,wait('paper-json')]
    for ext in ('json','csv'):
        actions += ['paper-'+ext,dialog(folder/('cn0.'+ext)),wait('paper-status'),shot(ext)]
    trees = app.run('comparison',actions)
    for ext in ('json','csv'):
        check(screen(trees[ext])['paper-status']['help']=='Saved · '+str(folder/('cn0.'+ext)), f'Export failed {ext}')
    meta = json.loads((folder/'cn0.json').read_text())
    sel = meta['selection']
    check(meta['time_basis']=='recording_elapsed' and meta['baseline_id']==1 and sel['gps_week_sow_bounds'] is None
          and sel['common_window_s']==[54,end] and sel['prn_filter_channels_only']==28 and
          [r['id'] for r in meta['runs']]==list(sources), 'Comparison metadata mismatch')
    rows = read_csv(folder/'cn0.csv')
    stats = sel['common_window_statistics_before_axis_crop']
    report['comparison'] = dict(rows=len(rows),statistics=stats,window=sel['common_window_s'],prn=28)
    offset = 0
    for rid,values in expected.items():
        hz = FS if rid==1 else 10_230_000
        signal = {1:'GPS-L5',2:'GPS-L2C',3:'GPS L1 C/A'}[rid]
        check(values and all(v[1] is not None for v in values), f'Expected continuous G28 observations #{rid}')
        for role in ('trace','input'):
            for sample,level,gps,p in values:
                r = rows[offset]
                offset += 1
                check((r['signal'],r['run_id'],r['role'],r['prn'],r['status'],r['time_basis'],r['x_unit'],r['y_unit'])==
                      (signal,str(rid),role,'28','observed','recording_elapsed','Elapsed time (s)','C/N0 (dB-Hz)')
                      and int(r['sample'])==sample and float(r['elapsed_s'])==float(r['x'])==sample/hz
                      and float(r['y'])==level and r['gps_week']==(str(gps[0]) if gps else '')
                      and (float(r['gps_sow'])==float(gps[1]) if gps else not r['gps_sow']), f'G28 mismatch row {offset}: {r}')
                xyz = [r['ecef_'+axis+'_m'] for axis in 'xyz']
                check(list(map(float,xyz))==list(map(float,p['ecef'])) if p and role=='trace' else not any(xyz),
                      f'Unexpected ECEF at row {offset}')
    check(offset==len(rows), 'Unexpected comparison rows')
    check_statistics(stats, evidence)


def damaged(app, original, folder, l2, mode, report):
    shutil.copyfile(original.db,app.db)
    check(sha(original.db)==sha(app.db),'Library copy changed')
    if mode!='missing':
        dest = app.root/folder.name
        for src in folder.rglob('*'):
            if not src.is_file():
                continue
            rel = src.relative_to(folder)
            path = dest/rel
            path.parent.mkdir(exist_ok=True, parents=True)
            with path.open('xb') as f:
                data = src.read_bytes()
                if rel==Path('epochs/records'):
                    if mode=='truncated':
                        data = data[:-1]
                    else:
                        # Alter one ASCII digit in the final publication, leaving valid JSON,
                        # byte counts, indexes, event stream and SQLite tail untouched.
                        tail = json.loads(table(app.db)[1]['snapshot'])['l2c']['epochs'][-1]
                        value = next(c['cn0_dbhz'] for c in tail['channels'] if c['prn']==28)
                        check(data.count(value.encode())==1 and value[0].isdigit(), 'Ambiguous G28 test value')
                        offset = data.index(value.encode())
                        data = data[:offset]+bytes([data[offset]^1])+data[offset+1:]
                        report['bitflip'] = dict(offset=offset, sqlite=value, original_sha256=sha(src),
                            modified=data[offset:offset+len(value)].decode(), copy_sha256=hashlib.sha256(data).hexdigest())
                f.write(data)
        if mode == 'bitflip':
            before = (folder/'epochs/records').read_bytes()
            after = (dest/'epochs/records').read_bytes()
            bit = report['bitflip']['offset']
            check(len(before)==len(after) and before[:bit]==after[:bit] and before[bit+1:]==after[bit+1:]
                  and before[bit]^after[bit]==1, 'Expected exactly one flipped bit in the copied payload')
            if (dest/'epochs/complete').read_bytes()[:8] == b'GNSL5V02':
                try:
                    list(blocks(dest/'epochs', SAMPLES))
                except ValueError as exc:
                    check(str(exc).startswith('Segment CRC ') and str(exc).endswith(f' {(SAMPLES-1)//SPAN}'),
                          f'Unexpected V02 error: {exc}')
                    report['bitflip']['crc_failure'] = str(exc)
                else:
                    raise ValueError('Independent V02 reader missed the corrupted tail')
    app.saved = hashes(app.db)
    # finish_session clears the failure feedback. Photograph the live retry state before close.
    actions = [wait('current-run-2'),wait('l2c-diagnostics'),'record-1']
    # A V01 reader may silently accept structurally valid corruption. Capture either outcome
    # in real time, then require the explicit failure state. A pending load cannot pass.
    if mode!='bitflip':
        actions.append(wait('replay-retry-1'))
    tree = app.run('reject',actions,close=False,realtime=mode=='bitflip')['final']
    s = labels(tree)
    if mode=='bitflip' and 'current-run-1' in s:
        dest = app.root/'accepted/epochs.csv'
        tree = app.run('accepted',['record-1',wait('current-run-1'),wait('l2c-diagnostics'),'l2c-last',
                                   'l2c-export',dialog(dest)],close=False)['final']
        value = next(r['cn0_dbhz'] for r in read_csv(dest) if r['epoch']=='300' and r['prn']=='28')
        report['bitflip'].update(exported=value, status=labels(tree)['run-status'],
            ui=[e['text'] for e in tree['elements'] if e.get('text') and 'l2c-g28' in e['path'].split('/')])
        raise ValueError(f'L5 replay accepted corrupt final G28 C/N0: {report["bitflip"]}')
    check(s.get('replay-status-1')=='Replay failed #1' and 'replay-retry-1' in s and
          'current-run-2' in s and 'current-run-1' not in s,
          'Corrupt L5 replay was not rejected')
    view(tree,l2,len(l2)-1,l5=False)
    if mode == 'bitflip':
        report['bitflip']['rejection'] = s['replay-status-1']


def cancel(app, iq, report):
    app.run('stop',draft(iq,'l5')+[wait('l2c-progress'),'l2c-cancel',wait('record-1')])
    rows = table(app.db)
    row = rows[1]
    check(len(rows)==1 and row['outcome']=='Cancelled' and row['snapshot'] is None
          and 0<=row['samples']<iq.stat().st_size//2 and not list(app.root.rglob('complete')), 'Cancelled run committed data')
    report['cancelled_samples'] = row['samples']


def main():
    import l5_accuracy

    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('binary','iq','out','l2c-iq','l1-iq','reference','truth'):
        parser.add_argument('--'+name, type=Path, required=name in ('binary','iq','out'))
    parser.add_argument('--healthy', action='store_true', help='Require healthy synthetic fixes, skip the LabSat comparison')
    parser.add_argument('--policy', choices=l5_accuracy.POLICIES, default='strict')
    args = parser.parse_args()
    research = args.policy != 'strict'
    if research and (args.healthy or args.l1_iq or args.l2c_iq):
        parser.error('non-strict checks expect only the LabSat L5 recording and optional G28 reference')
    if args.healthy and (args.l1_iq or args.l2c_iq or args.reference) or args.truth and not args.healthy:
        parser.error('--truth requires --healthy, which excludes comparison and G28 reference inputs')
    binary, iq = args.binary.resolve(strict=True), args.iq.resolve(strict=True)
    check(binary.is_file() and os.access(binary,os.X_OK), 'Expected executable gnsscope')
    inputs = {'l5':iq}
    if not args.healthy:
        if not research:
            inputs['l2c'] = (args.l2c_iq or iq.with_name('File_L2C.dat')).resolve(strict=True)
        if args.l1_iq:
            inputs['l1'] = args.l1_iq.resolve(strict=True)
        check(iq.stat().st_size==2*SAMPLES,'Expected the complete LabSat4 L5 recording')
    for p in inputs.values():
        check(p.is_file() and p.stat().st_size>0 and p.stat().st_size%2==0, f'Invalid Int8 IQ {p}')
    if args.reference:
        for name in ('Q5_28.csv','I5_cnav.csv'):
            check((args.reference/name).is_file(), f'Missing {name}')
    if args.truth:
        check(args.truth.is_file(),'Missing truth CSV')
    out = fresh_directory(args.out)
    report = dict(passed=False, profile='healthy' if args.healthy else 'LabSat4', argv=sys.argv, policy=args.policy,
                  script_sha256=sha(Path(__file__)), binary=binary, binary_before=sha(binary),
                  inputs={k:dict(path=p,bytes=p.stat().st_size,mtime=p.stat().st_mtime_ns) for k,p in inputs.items()},
                  failures={}, checks={})

    def test(name, fn, *params, **kwargs):
        try:
            result = fn(*params,**kwargs)
            report['checks'][name] = True if result is None else result
        except Exception:
            report['failures'][name] = traceback.format_exc()
            print(report['failures'][name],file=sys.stderr,flush=True)

    try:
        app = Desktop(out/'desktop',binary,report)
        app.run('english',['language-en','settings-appearance','scheme-dark'],True)
        snap,tree = create(app,iq,'l5',1,args.policy)
        epochs,folder = archive(app,snap,args.healthy,args.reference,report,args.policy)
        test('l5_csv',verify_csv,app.root/'l5/epochs.csv',epochs,True,args.healthy)
        test('health_audit', l5_accuracy.audit, app.root, policy=args.policy)
        test('english',view,tree,epochs,len(epochs)-1)
        if args.truth:
            test('truth',truth_check,epochs,args.truth,report)
        test('replay',replay,app,epochs,args.healthy,report)
        if research:
            test('research_preset', research_preset, app, args.policy)
            test('policy_comparison', policy_comparison, app, iq, args.policy)
        elif not args.healthy:
            for band in ('l2c', 'l5'):
                name = band + '-search'
                test(name, configured_search, Desktop(out/name, binary, report), inputs[band], band)
            test('cancel',cancel,Desktop(out/'cancel',binary,report),iq,report)
            snap,tree = create(app,inputs['l2c'],'l2c',2)
            l2 = snap['l2c']['epochs']
            check(len(l2)==549 and sum(bool(e['solution']) for e in l2)==334, 'Unexpected L2C fix coverage')
            test('l2c_csv',verify_csv,app.root/'l2c/epochs.csv',l2,False)
            test('l2c_view',view,tree,l2,len(l2)-1,l5=False)
            for name in ('missing','truncated','bitflip'):
                test(name,damaged,Desktop(out/name,binary,report),app,folder,l2,name,report)
            sources = {1:epochs,2:l2}
            if args.l1_iq:
                snap,_ = create(app,inputs['l1'],'l1',3)
                sources[3] = snap['epochs']
            test('comparison',compare,app,sources,report)
        report['completed_rows'] = app.saved
        check(hashes(app.db)==app.saved and len(app.saved)==len(inputs)+int(research), 'Completed run integrity failure')
        check(report['archive']['files']=={str(p.relative_to(folder)):sha(p) for p in folder.rglob('*') if p.is_file()},
              'L5 archive changed during testing')
        for k,p in inputs.items():
            check(report['inputs'][k]==dict(path=p,bytes=p.stat().st_size,mtime=p.stat().st_mtime_ns), f'Changed input {p}')
        report['passed'] = not report['failures']
    except Exception:
        report['failures']['workflow'] = traceback.format_exc()
        print(report['failures']['workflow'],file=sys.stderr)
    finally:
        report['binary_after'] = sha(binary) if binary.is_file() else None
        if report['binary_before']!=report['binary_after'] or any(a['binary_before']!=report['binary_before']
                or a['binary_after']!=report['binary_before'] for a in report.get('launches',{}).values()):
            report['failures']['binary'] = 'Executable changed'
            report['passed'] = False
        save(out/'summary.json',report)
        print('PASS' if report['passed'] else 'FAIL',out/'summary.json',flush=True)
    return 0 if report['passed'] else 1


if __name__=='__main__':
    sys.exit(main())
