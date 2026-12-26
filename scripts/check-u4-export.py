"""Check U4 comparison exports through Rune using the round-five recording library.

Run from the project root with --binary, --library and a fresh --out below
target/qa. The native save dialog response is scripted. No receiver
reruns, injected preferences or synthetic observations are used. The five
exported JSON reports must carry the package version of the build under test
(crates/gnsscope/Cargo.toml), or the version passed with --expect-version for
historical binaries and candidates built from another tree.
Add --experiment-report for 0.8.2 and later to check the offline HTML report
and reproduce it from a second, unmigrated copy of the source library.
"""

import argparse
import csv
import json
import math
import os
import re
import runpy
import struct
import subprocess
import sys
import traceback
import xml.etree.ElementTree as ET
import zlib
from collections import Counter
from pathlib import Path

from qa_common import (MANIFEST, ROOT, VersionError, choice_surface, digest, four_run_digest, manifest_version,
                       new_output, require, resolve_version, save, valid_version)

# Preserve the offline version-checking API used by the U4 regression suite.
__all__ = ('MANIFEST', 'ROOT', 'VersionError', 'manifest_version', 'resolve_version', 'valid_version',
           'EXPORT_NAMES', 'read_version', 'capture_version', 'check_versions')

HERE = Path(__file__).resolve()
ROUND = ROOT / 'target/rc070/round8'
EXPORTS = [('cn0',1,True,True), ('residual',2,False,True), ('height',3,False,True),
           ('trajectory',9,False,True), ('rms',2,False,False)]
EXPORT_NAMES = tuple(name for name, *_ in EXPORTS)

# Reuse the audited isolated launcher, typed SQLite fingerprints and evidence format.
qa = runpy.run_path(str(HERE.with_name('check-u3-workspace.py')))
wait, shot, text = qa['wait'], qa['shot'], qa['type_text']
elements, visible = qa['elements'], qa['visible']
ENTER = [qa['active'](1), wait('observations-history'), 'experiments-toggle', wait('experiments-search')]
READY = wait('experiments-prn-0')
WINDOW = [38, 80]
CROP = [40, 70]
PRN = 28
UNITS = ('Locked channels (count)', 'C/N0 (dB-Hz)', 'Residual (m)', 'Height (m)', 'Speed (m/s)',
         'PDOP (unitless)', 'East (m)', 'North (m)', 'Up (m)', 'North (m)')


def read_version(path):
    """Return the version field of an exported JSON report, or None when absent."""
    data = json.loads(Path(path).read_text(encoding='utf-8'))
    return data.get('version') if isinstance(data, dict) else None


def capture_version(audit, path):
    """Record an exported report's version once; missing or unreadable files leave it unset."""
    if 'version' in audit:
        return
    path = Path(path)
    if path.is_file():
        try:
            audit['version'] = read_version(path)
        except Exception:
            pass


def check_versions(exports, expected):
    """Check each attempted export JSON report against the expected version, item by item."""
    if not valid_version(expected):
        raise VersionError('version-invalid:expected', f'Invalid expected version {expected!r}')
    problems = []
    for name in EXPORT_NAMES:
        entry = exports.get(name)
        if not isinstance(entry, dict) or 'version' not in entry:
            continue
        value = entry['version']
        if value is None or value == '':
            problems.append((f'version-missing:{name}', f'{name}: export report has no version (found {value!r})'))
        elif not isinstance(value, str) or not valid_version(value):
            problems.append((f'version-invalid:{name}', f'{name}: export report version {value!r} is not a valid package version'))
        elif value != expected:
            problems.append((f'version-mismatch:{name}', f'{name}: expected {expected}, found {value}'))
    return problems


def select(case):
    trees = case.capture('selection', [*ENTER, 'experiments-filter-l1', shot('l1'), 'experiments-run-1',
        'experiments-filter-l2c', shot('l2c'), 'experiments-run-3', READY, 'experiments-filter-all',
        'experiments-gps', wait('experiments-retry')], loads=(1,))
    for name, ids in [('l1', {1}), ('l2c', {3, 4}), ('final', {1, 3, 4})]:
        keys = elements(trees[name])
        found = {int(k.split('-')[-1]) for k in keys if re.fullmatch('experiments-run-[0-9]+', k)}
        require(found == ids, f'{name} signal filter returned {found}')
    err = trees['final']
    visible(err, 'experiments-retry', 'experiments-remove-1', 'experiments-remove-3')
    messages = [e.get('text', '') for e in err['elements']]
    require(any(t.startswith(('#1 · No verified GPS time', '#1 · 无可靠 GPS 时间')) for t in messages)
            and not any(k.startswith(('experiments-plot-', 'experiments-prn-')) for k in elements(err)),
            'Expected refusal of GPS alignment for L1 without a week and no stale plots')
    case.report['gps_rejected'] = next(t for t in messages if t.startswith(('#1 · No verified', '#1 · 无可靠')))
    tree = case.capture('interval', [*ENTER, wait('experiments-retry'), 'experiments-elapsed', READY,
        'experiments-start', text(str(WINDOW[0])), 'experiments-end', text(str(WINDOW[1])),
        'experiments-apply', READY, f'experiments-prn-{PRN}', READY, 'experiments-component-cm-cl', READY,
        shot('both'), 'experiments-component-cm', READY], loads=(1,))
    a, b = 'experiments-component-cm', 'experiments-component-cm-cl'
    both, cm = [visible(tree[k], a, b, f'experiments-prn-{PRN}') for k in ('both', 'final')]
    require(choice_surface(both, b)['fill'] == choice_surface(cm, a)['fill'] != '#00000000'
            and choice_surface(both, a)['fill'] == choice_surface(cm, b)['fill'] == '#00000000',
            'Component selection did not switch')
    p = qa['preference'](case.db, 'experiments.v1')
    require(p['ids'] == [1, 3] and p['base'] == 1 and p['prn'] == PRN and not p['gps'] and p['window'] == WINDOW, p)
    case.report['selection'] = p
    return cm


def export(case, screen, name, k, both, single):
    key = f'experiments-plot-{k}-export'
    x, y, w, h = screen['experiments-scroll']['rect']
    top = screen[key]['rect'][1]
    actions = [*ENTER, READY]
    if both:
        actions += ['experiments-component-cm-cl', READY]
    if not single:
        actions += ['experiments-prn-0', READY]
    actions += [dict(type='scroll', x=x+w/2, y=y+h/2, dy=y+h*.32-top), shot('plot'), key, wait('paper-svg')]
    if k != 9:
        actions += ['paper-axis-x-min', text(str(CROP[0])), 'paper-axis-x-max', text(str(CROP[1]))]
    folder = case.db.parent / name
    formats = ['csv', 'json'] + (['svg', 'pdf', 'png'] if name == 'cn0' else [])
    paths = {fmt: folder / f'{name}.{fmt}' for fmt in formats}
    for fmt, path in paths.items():
        actions += ['paper-'+fmt, dict(type='file-dialog', path=str(path)), wait('paper-status'), shot(fmt)]
    trees = case.capture(name, actions, loads=(1,))
    visible(trees['plot'], key)
    for fmt, path in paths.items():
        notice = visible(trees[fmt], 'paper-'+fmt, 'paper-status')['paper-status']['help']
        require(notice in ('Saved · '+str(path), '已保存 · '+str(path)) and path.stat().st_size > 0, notice)
    return paths


def batch_exports(case, screen, version):
    """Save a preset, restart, then compare both batch scopes against the selected chart."""
    x, y, w, h = screen['experiments-scroll']['rect']
    key = 'experiments-plot-1-export'
    top = screen[key]['rect'][1]
    enter = [*ENTER, READY, dict(type='scroll', x=x+w/2, y=y+h/2, dy=y+h*.18-top), key, wait('paper-svg')]
    style = dict(monochrome=True, bold=True, hide_grid=True)
    save_actions = ['paper-axis-x-min', text('40'), 'paper-axis-x-max', text('70'),
                    'paper-axis-y-min', text('20'), 'paper-axis-y-max', text('55'),
                    'paper-mono', 'paper-bold', 'paper-grid', 'paper-preset-save', wait('paper-status')]
    saved = case.capture('preset', [*enter, *save_actions], loads=(1,))
    visible(saved['final'], 'paper-preset-save', 'paper-batch', 'paper-plots', 'paper-status')
    prefs = qa['preference'](case.db, 'paper.preset.v1')
    require(prefs['options'] == dict(width=2400, height=1500, x=CROP, y=[20,55], style=style), prefs)
    folder = case.db.parent / 'batch'
    current, all_plots = folder/'图表 1.json', folder/'plots.json'
    collision = case.db.parent / 'conflict-height.svg'
    collision.write_bytes(b'preserve this file')
    conflicts = case.db.parent / 'conflict.json'
    actions = [*enter, 'paper-preset-apply', wait('paper-status'), shot('applied')]
    for control, path, stage in [('paper-batch', current, 'current'), ('paper-plots', all_plots, 'plots'),
                                 ('paper-plots', conflicts, 'conflicts'), ('paper-batch', current, 'existing')]:
        actions.extend([control, dict(type='file-dialog', path=str(path)), wait('paper-status'), shot(stage)])
    trees = case.capture('batch', actions, loads=(1,))
    for stage in ('applied', 'current', 'plots', 'conflicts', 'existing'):
        visible(trees[stage], 'paper-status', 'paper-preset-apply', 'paper-batch', 'paper-plots')
    notice = elements(trees['existing'])['paper-status']['help']
    require('Manifest exists' in notice or '清单已存在' in notice, notice)
    one, many, partial = [json.loads(path.read_text()) for path in (current, all_plots, conflicts)]
    for manifest in (one, many, partial):
        require(manifest['schema'] == 'GNSScope.batch.v1' and manifest['version'] == version
                and manifest['overwrite'] is False, 'Wrong manifest header')
        require(all(f['report']['style'] == style for f in manifest['figures']), 'Lost preset after restart')
    require(one['counts'] == dict(saved=5, conflict=0, failed=0, cancelled=0), one['items'])
    paths = {i['format']: folder / i['file'] for i in one['items']}
    figures(paths)
    current_report = json.loads(paths['json'].read_text())
    require(current_report == one['figures'][0]['report'], 'Different standalone and embedded reports')
    require(current_report['x_limits'] == CROP and current_report['y_limits'] == [20,55], 'Lost manual axes')
    with paths['csv'].open(newline='') as data:
        rows = list(csv.DictReader(data))
    require(rows and all(40 <= float(r['elapsed_s']) <= 70 for r in rows), 'Wrong CSV interval')
    require(sum(s['samples'] for s in current_report['series']) == len(rows), 'Wrong sample counts')
    plots = {p['id']: p['report'] for p in many['figures']}
    require(len(plots) == sum(bool(re.fullmatch('experiments-plot-[0-9]+-export', k)) for k in screen),
            'Batch selection differs from the available charts')
    require(many['counts'] == dict(saved=len(plots), conflict=0, failed=0, cancelled=0), many['items'])
    for item in many['items']:
        slug, path = item['figure'], folder / item['file']
        metadata = plots[slug]
        require(metadata['x_limits'] == (None if slug == 'trajectory' else CROP), slug)
        require(metadata['y_limits'] == ([20,55] if slug == 'cn0' else None), slug)
        require(metadata['x_unit'] == ('East (m)' if slug == 'trajectory' else 'Elapsed time (s)'), slug)
        require(ET.parse(path).getroot().tag == '{http://www.w3.org/2000/svg}svg', slug)
        if slug == 'cn0':
            require(path.read_bytes() == paths['svg'].read_bytes() and metadata == current_report,
                    'Current and multi-plot exports differ')
    require(partial['counts'] == dict(saved=len(plots)-1, conflict=1, failed=0, cancelled=0)
            and [i['file'] for i in partial['items'] if i['status'] == 'conflict'] == [collision.name]
            and collision.read_bytes() == b'preserve this file', 'File conflict mishandled')
    return dict(preset=prefs, rows=len(rows), plots=len(plots), conflicts=1, restarted=True, figures=True)


def load(db):
    runs = {}
    with qa['readonly'](db) as conn:
        for rid, settings, source, snapshot in conn.execute(
                'SELECT id,settings,source,snapshot FROM analysis_runs WHERE id IN (1,3) ORDER BY id'):
            cfg, raw = json.loads(settings), json.loads(snapshot)
            rows = raw['epochs'] if rid == 1 else raw['l2c']['epochs']
            runs[rid] = cfg, Path(json.loads(source)['File']['path']).name, rows
    require(not any((e['telemetry']['position'] or {}).get('gps_week') is not None for e in runs[1][2]),
            'The GPS refusal case needs L1 with missing week')
    return runs


def number(value):
    return None if value is None else float(value)


def epoch(rid, e, both, single):
    # (lock, C/N0, admitted to PVT, signed residual), in archived channel order.
    channels = {}
    if rid == 1:
        t = e['telemetry']
        pos = t['position'] or {}
        age = pos.get('age_ms')
        fresh = (age if t.get('pvt_age_ms') is None else t['pvt_age_ms']) == 0 and age in (None, 0)
        if not fresh:
            pos = {}
        for c in t['satellites']:
            channels[c['prn']] = [c['channel'] == 'Healthy', c['cn0'], False, None]
        if fresh:
            for c in t['residuals']:
                obs = channels.setdefault(c['prn'], [False, None, False, None])
                # L1 archives serialize this one field as the shortest decimal for f32.
                obs[2] = bool(pos) and c['used'] and not c['excluded']
                obs[3] = struct.unpack('f', struct.pack('f', c['residual_m']))[0]
        sample, gps, height = e['start_sample'], None, pos.get('altitude_m')
        speed = pos.get('speed_mps')
    else:
        fresh, pos = True, e['solution'] or {}
        sample, gps = e['sample'], e['gps_time']
        gps = [gps[0], float(gps[1])] if gps else None
        height = float(pos['lla_deg_m'][2]) if pos else None
        speed = math.hypot(*map(float, e['velocity']['enu_mps'])) if pos and e['velocity'] else None
        for c in e['channels']:
            if not both or (c['cm_locked'] and c['cl_locked']):
                channels[c['prn']] = [c['cm_locked'], number(c['cn0_dbhz']), bool(pos) and c['used'], number(c['residual_m'])]
    if single:
        channels = {prn: obs for prn, obs in channels.items() if prn == PRN}
    xyz = list(map(float, pos['ecef'])) if pos else None
    return sample, gps, fresh, height, xyz, channels, speed, number(pos.get('pdop'))


def enu(p, ref):
    # WGS84 geodetic normal from an independent fixed-point latitude iteration.
    x, y, z = ref
    lon, radius = math.atan2(y, x), math.hypot(x, y)
    f = 1/298.257223563
    e2 = f*(2-f)
    lat = math.atan2(z, radius)
    for _ in range(12):
        s = math.sin(lat)
        lat = math.atan2(z + 6378137*e2*s/math.sqrt(1-e2*s*s), radius)
    u, v, w = [a-b for a, b in zip(p, ref)]
    horizontal = math.cos(lon)*u + math.sin(lon)*v
    return [-math.sin(lon)*u + math.cos(lon)*v, math.cos(lat)*w - math.sin(lat)*horizontal,
            math.sin(lat)*w + math.cos(lat)*horizontal]


def mean(values):
    return math.fsum(values)/len(values) if values else None


def rms(values):
    return math.sqrt(mean([x*x for x in values])) if values else None


def expected(runs, k, both, single, crop=CROP):
    units = 'Residual RMS (m)' if k == 2 and not single else UNITS[k]
    xunit = 'East (m)' if k == 9 else 'Elapsed time (s)'
    rows, series, stats, base = [], [], [], {}
    for idx, (rid, (cfg, filename, epochs)) in enumerate(runs.items()):
        hz = cfg['sample_rate_hz']
        data = [epoch(rid, e, both, single) for e in epochs]
        times = [e[0]/hz for e in data]
        steps = sorted(b-a for a,b in zip(times, times[1:]) if b>a)
        gap = steps[len(steps)//2]*1.6
        if rid == 1 and k >= 2:
            gap = cfg['pvt_output_rate_ms']*.0016
        full = [e for e in data if e[4]]
        window = [e for e in data if WINDOW[0] <= e[0]/hz <= WINDOW[1]]
        if rid == 1:
            base = {e[0]/hz: e[4] for e in window if e[4]}
            origin = next(iter(base.values()))
        cn, res, deltas = [], [], []
        component = 'L1 C/A' if rid == 1 else 'L2C CM+CL'
        label = component
        if rid == 3 and k <= 2:
            label = 'L2C CM+CL locked' if both else 'L2C CM tracking'
        label = f'#{rid} {label}' + (' (base)' if rid == 1 else '')
        signal = 'GPS L1 C/A' if rid == 1 else 'GPS-L2C'
        trace, inputs, last = [], [], None
        for sample, gps, fresh, height, xyz, channels, speed, pdop in window:
            t = sample/hz
            delta = enu(xyz, base[t]) if xyz and t in base else None
            if delta is not None:
                deltas.append(delta + [math.hypot(*delta)])
            cs = [v for lock,v,_,_ in channels.values() if lock and v is not None]
            rs = [v for _,_,used,v in channels.values() if used and v is not None]
            cn.extend(cs)
            res.extend(rs)
            locks = sum(obs[0] for obs in channels.values()) if channels else None
            x, y = t, (locks, mean(cs), mean(rs) if single else rms(rs), height, speed, pdop,
                       *(delta or [None]*3), None)[k]
            if k == 9:
                x, y = enu(xyz, origin)[:2] if xyz else (None, None)
            sampled = bool(channels) if k <= 1 else fresh
            status = 'not_sampled' if not sampled else 'missing' if y is None else 'observed'
            split = y is not None and (last is None or t-last > gap)
            if k <= 1 or fresh:
                last = t if y is not None else None
            if k != 9 and not crop[0] <= t <= crop[1]:
                continue
            row = dict(run_id=rid, constellation='GPS', signal=signal, component=component, source_kind='file_unverified',
                       prn=PRN if single and k<=2 else None, series=label, role='trace', time_basis='recording_elapsed',
                       sample=sample, elapsed_s=t, gps_week=gps[0] if gps else None, gps_sow=gps[1] if gps else None,
                       bin=None, x=x, x_unit=xunit, y=y, y_unit=units, power_dbfs=None, status=status,
                       break_before=str(split).lower(), prompt_i=None, prompt_q=None, baseline_id=1)
            axes = ['ecef_'+axis+'_m' for axis in 'xyz']
            row.update(zip(axes, xyz or [None]*3))
            trace.append(row)
            if k in (1, 2):
                for prn, (locked, level, used, residual) in channels.items():
                    value = level if k == 1 else residual
                    reason = 'observed' if value is not None else 'missing'
                    if k == 1 and not locked:
                        reason = 'unlocked'
                    if k == 2 and not used:
                        reason = 'not_used' if fresh else 'not_sampled'
                    inputs.append(dict(row, role='input', series=label+' channel', prn=prn, y=value, status=reason,
                        y_unit='Signed residual (m)' if k == 2 and not single else units, break_before='false',
                        **dict.fromkeys(axes)))
        for group in (trace, inputs):
            if not group:
                continue
            rows.extend(group)
            bounds = [dict(sample=r['sample'], elapsed_s=r['elapsed_s'],
                           gps_week_sow=[r['gps_week'],r['gps_sow']] if r['gps_week'] else None)
                      for r in (group[0], group[-1])]
            series.append(dict(name=group[0]['series'], run_index=idx, input_only=group is inputs,
                samples=len(group), status=dict(Counter(r['status'] for r in group)), time_bounds=bounds,
                breaks=sum(r['break_before']=='true' for r in group), prns=sorted({r['prn'] for r in group if r['prn']})))
        stats.append(dict(id=rid, fixes=sum(bool(e[4]) for e in window), matched=len(deltas),
            full_run_timed_fixes=sum(bool(e[1]) for e in full), full_run_fixes=len(full), cn0_count=len(cn),
            cn0_mean_dbhz=mean(cn), residual_count=len(res), residual_rms_m=rms(res),
            enu_3d_rms_m=[rms([d[i] for d in deltas]) for i in range(4)]))
    selection = dict(prn_filter_channels_only=PRN if single else None, l2c_channels_require_cm_and_cl_lock=both,
        common_window_s=WINDOW, gps_week_sow_bounds=None, origin_ecef_m=origin, reference='relative only',
        common_window_statistics_before_axis_crop=stats)
    return rows, dict(schema='GNSScope.figure.v1', baseline_id=1, time_basis='recording_elapsed', x_unit=xunit,
                      y_unit=units, x_limits=None if k==9 else crop, y_limits=None, power_unit=None, size_px=[2400,1500],
                      dpi=300, selection=selection, series=series)


def report_statistics(rid, run, ref, traces):
    cfg, _, epochs = run
    if rid == 1:
        scans = [a for e in epochs for a in e['telemetry']['acquisitions']
                 if a['prn'] == PRN and WINDOW[0] <= a['at_ms']/1000 <= WINDOW[1]]
        peaks = [struct.unpack('f', struct.pack('f', a['peak_ratio']))[0] for a in scans]
    else:
        scans = []
        peaks = [float(c['ratio']) for e in epochs if WINDOW[0] <= e['sample']/cfg['sample_rate_hz'] <= WINDOW[1]
                 for c in e['channels'] if c['prn'] == PRN and c['cm_locked'] and c['cl_locked'] and c.get('ratio') is not None]
    attempts = sum(row['status'] != 'not_sampled' for row in traces[3])
    stats = {key: ref[key] for key in ('fixes', 'cn0_count', 'cn0_mean_dbhz', 'residual_count', 'residual_rms_m')}
    stats.update(stored_scans=sum(a['scans'] for a in scans) if scans else None,
                 detected_groups=sum(a['detected'] for a in scans) if scans else None,
                 max_peak_ratio=max(peaks, default=None),
                 fix_rate_percent=100*ref['fixes']/attempts if attempts else None)
    for key, k in [('mean_locks', 0), ('mean_height_m', 3), ('mean_speed_mps', 4), ('mean_pdop', 5)]:
        stats[key] = mean([row['y'] for row in traces[k] if row['status'] == 'observed'])
    stats.update(zip(('east_rms_m', 'north_rms_m', 'up_rms_m', 'rms_3d_m'), ref['enu_3d_rms_m']))
    return stats


def experiment_report(case, runs, version):
    path = case.db.parent / 'experiment' / 'report.html'
    button = 'experiments-report-export'
    trees = case.capture('experiment', [*ENTER, READY, 'experiments-component-cm-cl', READY,
                         'experiments-origin-1-recorded', 'experiments-origin-3-recorded',
                         button, dict(type='file-dialog', path=str(path)), wait('paper-status')], loads=(1,))
    notice = visible(trees['final'], button, 'paper-status')['paper-status']['help']
    require(notice in ('Saved · '+str(path), '已保存 · '+str(path)), notice)
    html = path.read_text(encoding='utf-8')
    require(html.count('<script') == 2 and html.count('<figure>') == 10 and '<svg ' in html,
            'Expected two JSON blocks and ten figure sections in the offline report')
    require(str(ROOT) not in html, 'Local path leaked into experiment report')

    def block(name):
        start = f'<script type="application/json" id="gnsscope-{name}">'
        return json.loads(html.split(start, 1)[1].split('</script>', 1)[0])

    recipe, data = block('recipe'), block('results')
    require(recipe['schema'] == 'GNSScope.experiment.v1' and recipe['version'] == version and
            recipe['baseline_id'] == 1 and recipe['reference'] == {'kind':'baseline'} and
            recipe['prn'] == PRN and recipe['require_cl'] and not recipe['gps'], 'Unexpected recipe')
    require(data['common_window_s'] == WINDOW and data['time_basis'] == 'recording_elapsed' and
            len(data['figures']) == 10 and len(data['runs']) == len(recipe['runs']) == len(runs),
            'Incomplete experiment results')
    # The HTML uses the whole selected interval, independently of per-figure axis edits.
    by_run = {rid: [] for rid in runs}
    for metric, figure in enumerate(data['figures']):
        rows, oracle = expected(runs, metric, True, True, crop=WINDOW)
        for rid in runs:
            by_run[rid].append([r for r in rows if r['run_id'] == rid and r['role'] == 'trace'])
        traces = [s for s in oracle['series'] if not s['input_only']]
        require(figure['series'] == traces and figure['x_unit'] == oracle['x_unit'] and
                figure['y_unit'] == oracle['y_unit'], f'Coverage or units mismatch for metric {metric}')
    stats = oracle['selection']['common_window_statistics_before_axis_crop']
    for (rid, (cfg, name, _)), key, row, ref in zip(runs.items(), recipe['runs'], data['runs'], stats):
        require(key['id'] == row['id'] == rid and key['source'] == name and
                key['declared_origin'] == row['declared_origin'] == 'recorded' and
                case.expected[str(rid)]['snapshot'] == 'text:'+key['snapshot_sha256'] and
                row['source_kind'] == 'file_unverified' and 'defaulted_settings' not in row and
                all(row['settings'][k] == v for k, v in cfg.items()),
                f'Incorrect run identity or settings for #{rid}')
        actual = row['statistics']
        expected_stats = report_statistics(rid, runs[rid], ref, by_run[rid])
        require(actual.keys() == expected_stats.keys() and row['matched_fixes'] == ref['matched'] and
                row['epochs'] == len(by_run[rid][0]) and row['full_run_fixes'] == ref['full_run_fixes'] and
                row['full_run_timed_fixes'] == ref['full_run_timed_fixes'], f'Statistics for #{rid}')
        for name, want in expected_stats.items():
            got = actual[name]
            require(want == got or (want is not None and got is not None and
                    math.isclose(got, want, rel_tol=2e-13, abs_tol=1e-14)), f'#{rid} {name} {got} != {want}')
    other = qa['copy_db'](Path(case.report['library']), case.db.parent.parent/'recompute', case.report['source_sha256'])
    verified = other.parent / 'verified.html'
    command = [str(case.binary), '--recompute-report', str(path), str(verified)]
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(other))
    subprocess.run(command, env=env, check=True, timeout=60)
    require(verified.read_bytes() == path.read_bytes(), 'Recomputed HTML differs')
    require(subprocess.run(command, env=env, capture_output=True, timeout=60).returncode != 0,
            'Recomputation accepted an existing destination')
    require(digest(verified) == digest(path) and digest(other) == case.report['source_sha256'],
            'Recomputation changed a file')
    qa['unchanged'](other, case.expected)
    return dict(sha256=digest(path), version=version, bytes=path.stat().st_size, figures=html.count('<svg '),
                epochs=[r['epochs'] for r in data['runs']], recomputed=True)


def figures(paths):
    png = paths['png'].read_bytes()
    require(png.startswith(b'\x89PNG\r\n\x1a\n'), 'Bad PNG signature')
    pos, chunks = 8, {}
    while pos < len(png):
        n, tag = struct.unpack_from('>I4s', png, pos)
        data = png[pos+8:pos+8+n]
        require(zlib.crc32(tag+data) == struct.unpack_from('>I', png, pos+8+n)[0], f'PNG CRC {tag}')
        chunks[tag] = chunks.get(tag, b'') + data
        pos += n+12
    require(tag == b'IEND' and struct.unpack('>IIBBBBB', chunks[b'IHDR']) == (2400,1500,8,2,0,0,0), 'PNG geometry')
    require(struct.unpack('>IIB', chunks[b'pHYs']) == (11811,11811,1), 'PNG density')
    pixels = zlib.decompress(chunks[b'IDAT'])
    require(len(pixels) == 7201*1500 and len(set(pixels)) > 100, 'Empty PNG')
    svg = ET.parse(paths['svg']).getroot()
    require(svg.tag == '{http://www.w3.org/2000/svg}svg' and svg.get('viewBox') == '0 0 720 450'
            and not svg.findall('.//{*}image') and 'G28' in ''.join(svg.itertext()) and
            sum(len(p.get('d','')) > 100 for p in svg.findall('.//{*}path')) >= 2, 'Invalid vector SVG')
    pdf = paths['pdf'].read_bytes()
    start = re.search(rb'startxref\s+(\d+)\s+%%EOF\s*$', pdf)
    require(start and pdf[int(start[1]):].startswith(b'xref') and pdf.startswith(b'%PDF-1.4') and
            b'/Image' not in pdf and b'G28' in pdf and b'/Type /Page ' in pdf and pdf.count(b' l\n') > 100,
            'Invalid vector PDF')


def verify(runs, paths, k, both, single, audit):
    rows, metadata = expected(runs, k, both, single)
    report = json.loads(paths['json'].read_text())
    audit.setdefault('version', read_version(paths['json']))
    audit['files'] = {p.name: dict(bytes=p.stat().st_size, sha256=digest(p)) for p in paths.values()}
    differences = []

    def check(path, actual, want, derived=False):
        if isinstance(want, dict):
            for key, value in want.items():
                check(f'{path}.{key}', actual[key], value, key in ('cn0_mean_dbhz','residual_rms_m'))
            return
        if isinstance(want, list):
            require(len(actual) == len(want), f'{path} length {len(actual)} != {len(want)}')
            for i, value in enumerate(want):
                check(f'{path}[{i}]', actual[i], value)
            return
        if isinstance(want, float) and actual is not None:
            actual = float(actual)
            # Only computed quantities incur arithmetic error. Original numbers must round-trip exactly.
            if derived and math.isclose(actual, want, rel_tol=2e-13, abs_tol=4e-9 if k==9 else 1e-14):
                return
        if actual != want or (isinstance(want, bool) and type(actual) is not bool):
            differences.append(dict(field=path, expected=want, actual=actual))

    check('report', report, metadata)
    require(len(report['runs']) == 2, 'Expected exactly two exported runs')
    for r, (rid, (cfg, name, _)) in zip(report['runs'], runs.items()):
        check(f'run{rid}', r, dict(id=rid, source=name, name=name, signal='GPS L1 C/A' if rid==1 else 'GPS-L2C',
              component='L1 C/A' if rid==1 else 'L2C CM+CL', source_kind='file_unverified', constellation='GPS',
              encoding='Int8 IQ', settings=cfg))
    with paths['csv'].open(newline='', encoding='utf-8') as f:
        reader = csv.DictReader(f)
        require(sorted(reader.fieldnames) == sorted(rows[0]), 'Unexpected CSV columns')
        actual = list(reader)
    audit['rows'] = len(actual)
    audit['status'] = dict(Counter(r['status'] for r in actual))
    require(len(actual) == len(rows), f'{len(actual)} rows instead of {len(rows)}')
    for line, (r, want) in enumerate(zip(actual, rows), 2):
        require(None not in r, f'Extra CSV fields at line {line}')
        for key, value in want.items():
            derived = (k==9 and key in ('x','y')) or (key=='y' and not single and r['role']=='trace')
            if not isinstance(value, float):
                value = '' if value is None else str(value)
            check(f'csv:{line} #{want["run_id"]} sample={want["sample"]}.{key}', r[key], value, derived)
    audit['mismatches'] = dict(Counter(d['field'].split('.')[-1] for d in differences))
    save(paths['csv'].parent/'differences.json', differences)
    require(not differences, f'{len(differences)} differences, first: {differences[:1]}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('binary','library','out'):
        parser.add_argument('--'+name, required=True, type=Path)
    parser.add_argument('--experiment-report', action='store_true', help='Check offline HTML and recomputation')
    parser.add_argument('--expect-version', help='Expected package version; default: gnsscope '
                        '[package] version in crates/gnsscope/Cargo.toml of the build under test')
    args = parser.parse_args()
    binary, src = args.binary.resolve(strict=True), args.library.resolve(strict=True)
    require(sys.platform == 'darwin' and binary.is_file() and os.access(binary, os.X_OK), 'Need macOS Rune binary')
    source_sha = four_run_digest(src)
    out = new_output(args.out, ROUND)
    report = dict(passed=False, argv=sys.argv, binary=qa['identity'](binary), library=str(src), source_sha256=source_sha,
                  script_sha256=digest(HERE), launcher_sha256=digest(HERE.with_name('check-u3-workspace.py')),
                  expected_version=None, expected_source=None, failures={}, exports={})
    original = report['original'] = qa['records'](src)
    db = qa['copy_db'](src, out/'private', report['source_sha256'])
    case = qa['Case'](binary, db, original, report)

    def failure(name):
        report['failures'][name] = traceback.format_exc()
        print(name, report['failures'][name], file=sys.stderr, flush=True)

    try:
        require(set(original)=={'1','2','3','4'}, 'Expected mixed four-record fixture')
        try:
            expected, source = resolve_version(args.expect_version)
        except VersionError as error:
            report['failures'][error.key] = f'{error.key}: {error}'
            print(error.key, report['failures'][error.key], file=sys.stderr, flush=True)
            expected = None
        else:
            report['expected_version'], report['expected_source'] = expected, source
        if expected is not None:
            runs = load(db)
            report['component_counts'] = dict(Counter(f"cm={c['cm_locked']} cl={c['cl_locked']}" for e in runs[3][2]
                                                      for c in e['channels'] if c['prn']==PRN))
            screen = select(case)
            if tuple(map(int, expected.split('-')[0].split('+')[0].split('.'))) >= (0, 8, 6):
                try:
                    report['batch'] = batch_exports(case, screen, expected)
                except Exception:
                    failure('batch')
            if args.experiment_report:
                try:
                    report['experiment_report'] = experiment_report(case, runs, expected)
                except Exception:
                    failure('experiment_report')
            for name, k, both, single in EXPORTS:
                audit = report['exports'][name] = dict(passed=False)
                try:
                    paths = export(case, screen, name, k, both, single)
                    # Capture the exported version before verify; a verification error must not hide it.
                    capture_version(audit, paths['json'])
                    if name == 'cn0':
                        try:
                            figures(paths)
                            report['figures_verified'] = True
                        except Exception:
                            failure('figures')
                    verify(runs, paths, k, both, single, audit)
                    audit['passed'] = True
                except Exception:
                    # An export that failed after writing its JSON report still reports a version.
                    capture_version(audit, case.db.parent / name / f'{name}.json')
                    failure(name)
            for key, detail in check_versions(report['exports'], expected):
                report['failures'][key] = detail
                print(key, detail, file=sys.stderr, flush=True)
    except Exception:
        failure('workspace')
    finally:
        try:
            qa['checkpointed'](src)
            report['source_sha256_after'] = digest(src)
            report['binary_after'] = qa['identity'](binary)
            qa['unchanged'](src, original)
            qa['unchanged'](db, original)
            report['analysis_runs_unchanged'] = True
            require(report['binary_after'] == report['binary'], 'Binary changed')
            require(report['source_sha256_after'] == report['source_sha256'], 'Library changed')
        except Exception:
            failure('integrity')
        report['passed'] = not report['failures'] and len(report['exports']) == 5
        save(out/'summary.json', report)
        print(out/'summary.json', flush=True)
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
