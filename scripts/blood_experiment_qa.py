#!/usr/bin/env python3
"""Recalculate Blood experiment statistics and check offline reproducibility."""

import argparse
import csv
import hashlib
from html import escape
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zlib

from blood_iq import b1i, ca_options, components
from blood_qa import CASES, ROOT, db_session, require, rms


def read_epochs(db, run):
    path = db.with_name(f'{db.name}.run-{run}')
    with (path / 'index').open() as index, (path / 'records').open('rb') as binary:
        next(index)
        for line in index:
            mark = json.loads(line)
            require(binary.tell() == mark['offset'], 'record offset')
            yield json.loads(zlib.decompress(binary.read(mark['size'])))


def stats(epochs):
    locks, cn, residuals, heights, speeds, dilution, peaks, errors = [], [], [], [], [], [], [], []
    attempts = 0
    for epoch in epochs:
        if epoch.get('pvt_due') is not False:
            attempts += 1
        else:
            require(epoch['candidates']['selected'] is None, 'fix outside a PVT epoch')
        count = 0
        peaks.extend(epoch['peaks'])
        for row in epoch['rows']:
            pilot = row['pilot']
            component = pilot if pilot and pilot['key']['part'] in ('Q5', row['source']) else row['data']
            if component['state'] == 'Locked' and component['reading']:
                count += 1
                cn.append(component['reading']['cn0'])
            if row['used'] and row['residual'] is not None:
                residuals.append(row['residual'])
        locks.append(count)
        fixes = epoch['candidates']
        if fixes['selected']:
            fix = fixes[fixes['selected'].lower()]
            heights.append(fix['llh']['height'])
            if fix['velocity']:
                speeds.append(math.hypot(*fix['velocity']['ecef'].values()))
            dilution.append(fix['dop']['pdop'])
            pos = fix['ecef']
            # At lat=lon=0, ENU is exactly (Y, Z, X-a).
            errors.append((pos['y'], pos['z'], pos['x'] - 6378137))

    def mean(xs):
        return statistics.fmean(xs) if xs else None

    e, n, u = map(rms, zip(*errors)) if errors else (None, None, None)
    return dict(scans=len(peaks) or None, detections=sum(p['detected'] for p in peaks) if peaks else None,
                peak_ratio=max((p['ratio'] for p in peaks), default=None), mean_locked=mean(locks),
                mean_cn0_dbhz=mean(cn), residual_rms_m=rms(residuals) if residuals else None, fixes=len(errors),
                 availability_percent=100*len(errors)/attempts if attempts else None, mean_height_m=mean(heights), mean_speed_mps=mean(speeds),
                mean_pdop=mean(dilution), east_rms_m=e, north_rms_m=n, up_rms_m=u,
                position_rms_m=rms([math.hypot(*v) for v in errors]) if errors else None,
                residual_count=len(residuals), cn_count=len(cn)), len(locks), attempts


def check_metrics(actual, expected):
    require(actual.keys() == expected.keys() and len(expected) == 17, 'metric names')
    for key, value in expected.items():
        if value is None:
            require(actual[key] is None, (key, actual[key]))
        else:
            require(math.isclose(actual[key], value, abs_tol=1e-10, rel_tol=1e-11), (key, actual[key], value))


def blocks(path):
    data = path.read_text(encoding='utf-8')
    embedded = re.findall(r'<script type="application/json" id="gnsscope-([^"]+)">(.*?)</script>', data, re.S)
    require(len(embedded) == 2 and data.count('<script') == 2 and data.count('</script>') == 2, 'HTML data blocks')
    require(all(not any(c in text for c in '<>&') for _, text in embedded), 'unescaped JSON in HTML')
    return {name: json.loads(text) for name, text in embedded}


def mixed_channels(call, root, db, bds, bds_rate):
    # The C/A and BeiDou inputs both contain PRN 4.
    # The experiment shares the elapsed window, never the channel identity.
    for run, tag, wrong in [(1, 'G04', 'C04'), (bds, 'c04', 'g04')]:
        for command in ('compare', 'figure'):
            files = [root/f'{command}-{run}-{i}.json' for i in range(3)]
            for path, value in zip(files, ('4', tag, wrong), strict=True):
                call(command, run, path, '--ecef', '6378137,0,0', '--prn', value, fail=value == wrong)
            require(files[0].read_bytes() == files[1].read_bytes() and not files[2].exists(), (command, tag))
    for a, b in ((1, bds), (bds, 1)):
        ids = f'{a},{b}'
        invalid = root/'invalid-mixed.json'
        for command in ('compare', 'figure'):
            for value in ('G04', 'C04', '33'):
                call(command, ids, invalid, '--prn', value, fail=True)
                require(not invalid.exists(), ('invalid mixed filter', command, ids, value))
        path = root/f'mixed-{a}.json'
        report = json.loads(call('compare', ids, path, '--prn', 4))
        require(report['window']['end'] == 2.013, 'mixed experiment overlap')
        for run, row, series in zip((a, b), report['rows'], json.loads(path.read_bytes())['series'], strict=True):
            rate = 2_046_000 if run == 1 else bds_rate
            require(row['run']['id'] == run and row['run']['settings']['rate'] == rate, 'mixed source')
            expected = []
            for e in read_epochs(db, run):
                if e['sample']/rate > 2.013:
                    break
                c = next(r['data'] for r in e['rows'] if r['prn'] == 4)
                cn0 = c['reading']['cn0'] if c['state'] == 'Locked' and c['reading'] else None
                expected.append((e['sample'], cn0))
            require(len(expected) == (101 if run == 1 else 10) and any(v is not None for _, v in expected), run)
            require([(d['sample'], d['cn0']) for d in series] == expected, ('mixed PRN 4', run))


def exercise(binary, root, recording):
    db = root / 'store.sqlite3'

    def call(name, *args, fail=False):
        proc = subprocess.run([binary, '--'+name, db, *map(str, args)], capture_output=True,
                              env=dict(os.environ, BLOOD_THREADS='4'), timeout=200)
        require(proc.returncode == (2 if fail else 0), (name, args, proc.returncode, proc.stderr[:500]))
        return proc.stderr if fail else proc.stdout

    options = ca_options(root)
    # Win32 forbids angle brackets and double quotes in a file name. Both
    # variants must survive HTML escaping and the embedded JSON round trip.
    name = "测量 & 'test'.iq" if os.name == 'nt' else '测量 <script> & "test".iq'
    source = options[1].rename(root / name)
    options[1] = source
    for _ in range(8):
        call('queue', *options)
    require(len(call('batch').splitlines()) == 8, 'run count')
    source.unlink()
    run = 1
    if recording:
        run = json.loads(call('run', *CASES[recording].args()[1:]))['id']
    else:
        # Keep C04 on a different clock and let it outlast the 2.013 s GPS file.
        path = root/'C04.iq'
        with path.open('xb') as out:
            b1i(out, components(subprocess.check_output([binary, '--component-codes'], timeout=60)), 2200)
        bds = json.loads(call('run', 'B1I', path, '--prns', 'C04,C07', '--rate', 6138000,
                              '--interval-ms', 200, '--width', 1000, '--no-grid'))['id']
        path.unlink()
    fixed = root / 'reference.csv'
    fixed.write_text('x_m,y_m,z_m\n6378137,0,0\n')
    html = root / 'results.html'
    inp = db.with_name(f'{db.name}.run-{run}')
    before = db.read_bytes()
    expected, publications, attempts = stats(read_epochs(db, run))
    out = json.loads(call('compare', run, html, '--truth', fixed, '--zh', '--origins', 'synthetic'))
    require(out['independent'] and not out['paired'], 'reference mode')
    check_metrics(out['rows'][0]['stats'], expected)
    require(out['rows'][0]['publications'] == publications, 'publication count')
    if not recording:
        require((publications, attempts) == (101, 100), 'diagnostic tail counted as PVT')
    published = blocks(html)
    text = html.read_text(encoding='utf-8')
    require(published['results'] == out and root.name not in text and fixed.name not in text, 'report privacy')
    if not recording:
        require(out['rows'][0]['run']['settings']['file'] == name, 'recording basename')
        require(escape(name).replace('&#x27;', '&#39;') + '</h3>' in text, 'escaped recording name')
    require(hashlib.sha256((inp/'records').read_bytes()).hexdigest() == out['rows'][0]['run']['records_sha256'], 'digest')
    graphs = re.findall(r'<svg .*?</svg>', text, re.S)
    require(len(graphs) == 10, 'ten graphs')
    for graph in graphs:
        path = ET.fromstring(graph).find('.//*[@data-run]')
        attr = path.attrib
        count = publications if 'id="box-Locked"' in graph or 'id="box-Cn0"' in graph else attempts
        require(int(attr['data-observed']) + int(attr['data-missing']) == count, 'graph coverage')
        require(attr['d'].count('M') == int(attr['data-segments']), 'segment coverage')
        require(attr['d'].count('M') + attr['d'].count('L') == int(attr['data-plotted']), 'plotted points')
    copy = root/'copy.html'
    fixed.unlink()
    call('recompute-report', html, copy)
    require(html.read_bytes() == copy.read_bytes(), 'static recomputation')
    call('recompute-report', html, copy, fail=True)
    call('compare', '1,2', copy, fail=True)
    require(html.read_bytes() == copy.read_bytes(), 'report overwritten')
    copy.write_bytes(copy.read_bytes().replace(b'GNSScope ', b'Altered ', 1))
    failed = root/'failed.html'
    call('recompute-report', copy, failed, fail=True)
    require(not failed.exists(), 'partial report')
    if not recording:
        version = published['recipe']['version']
        require(text.count(version) == 2 and version == '0.8.9-blood.2', 'producer version')
        prior = root/'blood-1.html'
        prior.write_bytes(text.replace(version, '0.8.9-blood.1').encode())
        restored = root/'restored.html'
        call('recompute-report', prior, restored)
        require(prior.read_bytes() == restored.read_bytes(), 'previous preview report changed')
        for changed in [text.replace(version, 'unknown'), text.replace(version, '0.8.9-blood.1', 1)]:
            prior.write_bytes(changed.encode())
            call('recompute-report', prior, failed, fail=True)
            require(not failed.exists(), 'mismatched producer version accepted')
    for ids in ['1', '1,1', '1,2,3,4,5,6,7,8,9', '0,2', '2,123']:
        call('compare', ids, failed, fail=True)
    for extra in [('--gps',), ('--end', '1', '--start', '2'), ('--baseline', '3'), ('--prn', '64'),
                  ('--prn', 'C04'), ('--prn', '33'), ('--ecef', 'nan,4,5')]:
        call('compare', '1,2', failed, *extra, fail=True)
    require(not failed.exists(), 'invalid comparison produced a report')
    multi = root / 'eight.json'
    data = json.loads(call('compare', '1,2,3,4,5,6,7,8', multi, '--baseline', '7', '--start', '1', '--prn', '4'))
    series = json.loads(multi.read_bytes())['series']
    require(len(series) == 8 and all(s == series[0] for s in series), 'eight identical runs')
    require(data['window']['end'] == 2.013 and len(series[0]) == 52 and series[0][-1]['elapsed'] == 2.013, 'short tail')
    dest = root / 'all.csv'
    call('compare', '1,2', dest, '--start', '1', '--prn', 'g04')
    with dest.open() as f:
        rows = list(csv.DictReader(f))
        require(len(rows) == 104 and rows[-1]['x_m'] == '' and rows[-1]['used'] == '0', 'CSV nulls and zeros')
        for row, d in zip(rows, series[0] * 2):
            cn0 = float(row['cn0_dbhz']) if row['cn0_dbhz'] else None
            require(int(row['sample']) == d['sample'] and cn0 == d['cn0'], 'CSV and JSON disagree')
    svg = root / 'chart.svg'
    call('compare', '2,1', svg, '--mono', '--metric', 'cn0', '--width', '1200', '--height', '700')
    require(ET.parse(svg).getroot().attrib['width'] == '1200', 'figure size')
    dynamic_rms = None
    if recording == 'l1c-motion':
        import l2c_synthetic as scene
        track = root / 'moving.csv'
        with track.open('w') as f:
            writer = csv.writer(f)
            writer.writerow(['gps_week', 'gps_sow', 'x_m', 'y_m', 'z_m'])
            for t in range(241):
                writer.writerow([scene.WEEK, scene.T0+t/10, *scene.trajectory(t/10)[0]])
        moving = root / 'motion.html'
        result = json.loads(call('compare', run, moving, '--gps', '--truth', track))['rows'][0]
        require(result['matched'] == result['publications'] == 18, 'GPS matches')
        dynamic_rms = result['stats']['position_rms_m']
        require(0 < dynamic_rms < .32, dynamic_rms)
        call('recompute-report', moving, root/'moving-copy.html', track)
        with track.open('a') as f:
            f.write(f'{scene.WEEK},{scene.T0+25},1,2,3\n')
        call('recompute-report', moving, failed, track, fail=True)
        call('recompute-report', moving, failed, fail=True)
    if recording and recording.startswith('l5-'):
        call('compare', f'1,{run}', failed, '--gps', fail=True)
        require(not json.loads(call('compare', f'1,{run}', '-'))['paired'], 'L5 pairs')
    if recording == 'sjtu':
        mixed_channels(call, root, db, run, CASES['sjtu'].rate)
    elif not recording:
        mixed_channels(call, root, db, bds, 6_138_000)
    require(db.read_bytes() == before, 'analysis modified the SQLite file')
    with db_session(db) as conn:
        conn.execute("update jobs set phase='Running' where id=3")
    call('compare', '1,2', '-')
    with db_session(db) as conn:
        require(conn.execute('select phase from jobs where id=3').fetchone() == ('Running',), 'reader interrupted a worker')
    with (inp/'records').open('r+b') as f:
        lead = f.read(1)[0]
        f.seek(0)
        f.write(bytes([lead ^ 1]))
    call('recompute-report', html, failed, fail=True)
    require(not failed.exists(), 'damaged source accepted')
    print(json.dumps(dict(case=recording or 'generated', metrics=len(expected), plots=len(graphs), runs=len(series),
                          fixes=expected['fixes'], dynamic_rms=dynamic_rms)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/gnsscope-blood')
    parser.add_argument('--recording', choices=CASES)
    args = parser.parse_args()
    parent = ROOT / 'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-study-') as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.recording)


if __name__ == '__main__':
    main()
