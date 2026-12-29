"""Replay independently checked B1I/L1C inputs in a private Rune library."""
import argparse
from collections import defaultdict
from datetime import datetime, timedelta
from importlib import import_module
import json
from pathlib import Path
import re
import traceback

from PIL import Image

from qa_common import FGI_L1C, FGI_L1C_IQ, digest, fresh_directory, require

ui = import_module('check-l5-workbench')
edit = import_module('check-cnav-tuning').edit
WIDE, COMPACT = (1568, 900), (540, 520)
# kSps, IF, Doppler limit, PRNs, expected fix count, satellite to select
CASES = {
    'l1c-motion': (6250, 95625, 4500, '3,10,25,26,28,29,31,32', 18, 'G28'),
    'b1i-sjtu': (6250, 0, 6000, '1,2,3,4,5,6,7,8,9,13', 99, 'C06'),
    'b1i-rollover': (5000, -170375, 6000, '6,7,8,9,10,11,13,14', 66, 'C14'),
    'l1c-no-nav': (10230, 0, 1500, '28', 0, 'G28'),
    'l1c-skydel': (25000, 0, 5000, '4,5,9,11,12,18,20,25,26,28,29,31', 0, 'G04'),
    'b1i-fgi-full': (6500, 0, 6000, '7,9,10,11,13,14', 184, 'C11'),
}
STANDARD = ('l1c-motion', 'b1i-sjtu', 'b1i-rollover', 'l1c-no-nav')


def command(query):
    return ['commands', dict(type='type', text=query, every=.005), dict(type='key', name='Enter')]


def draft(iq, case):
    rate, offset, limit, prns, _, _ = CASES[case]
    steps = ['new-analysis', 'choose-data', ui.dialog(iq), 'signal-' + case[:3]]
    if case == 'l1c-no-nav':
        steps += ['signal-l1ca', ui.shot('ca'), 'signal-l1c']
    else:
        steps += edit('sample-rate', rate) + edit('intermediate-frequency', offset)
    steps += edit('doppler-max', limit) + edit('prn', prns)
    # Finish typing the entire list before the next scheduled control takes focus.
    steps[-1]['every'] = .005
    return steps + [ui.shot('draft'), 'start-analysis']


def message(frames, case):
    fields = dict(frames=len(frames), decision_sample_exclusive='', frame_start_sample='',
                  frame_week='', frame_sow='', subframe='', page='', toi='', corrected='')
    if frames:
        f = frames[-1]
        fields.update(decision_sample_exclusive=f['decision_sample_exclusive'], frame_start_sample=f['start_sample'],
                      page=f['page'])
        if case.startswith('b1i'):
            # The core frame CSV reports the orbit week upon assembly. Only D1 SF1
            # and D2 SF1 page 1 carry a week. The simulation deliberately offsets C13.
            week = ''
            if f['id'] == '1' and f['page'] in ('', '1'):
                week = 421 if case == 'b1i-fgi-full' else 608
                if case == 'b1i-rollover' and f['satellite'] == 'C13':
                    week -= 1
            fields.update(frame_week=week, frame_sow=format(int(f['bdt_start_ms'])/1000, '.12g'),
                          subframe=f['id'], corrected=f['corrected'])
        else:
            fields.update(frame_week=f['week'], frame_sow=f['start_sow'], toi=f['toi'],
                          corrected=sum(int(f[f'sf{i}_errors']) for i in (1, 2, 3)))
    return fields


def compare(case, folder, path):
    rate, offset, _, prns, count, _ = CASES[case]
    bds = case.startswith('b1i')
    scale = 'BDT' if bds else 'GPS'
    epochs, obs, frames = (ui.read_csv(folder/'parallel'/f'{k}.csv') for k in ('epochs', 'observations', 'frames'))
    rows = ui.read_csv(path)
    n = len(prns.split(','))
    require(len(rows) == len(obs) == len(epochs)*n > 0, (case, len(rows), len(obs)))
    require(sum(bool(e['x_m']) for e in epochs) == count, case)
    by_segment = defaultdict(list)
    for f in frames:
        by_segment[f['satellite'], f['segment']].append(f)
    for i, (r, o) in enumerate(zip(rows, obs)):
        e = epochs[i//n]
        require(o['sample'] == e['sample'] and None not in r and None not in r.values(), (case, i))
        fields = {k: e[k] for k in ('sample', 'elapsed_s', 'receiver_week', 'receiver_sow', 'available',
                                    'x_m', 'y_m', 'z_m', 'gdop', 'rms_m', 've_mps', 'vn_mps', 'vu_mps')}
        fields.update(epoch=i//n+1, signal='BDS-B1I' if bds else 'GPS-L1C', time_scale=scale,
                      sample_rate_hz=rate*1000, if_hz=offset, system_week=e[scale.lower()+'_week'],
                      system_sow=e[scale.lower()+'_sow'], used_satellites=e['used'], clock_bias_s=e['clock_s'])
        fields.update({k: o[k] for k in ('satellite', 'used', 'pseudorange_m', 'tx_week', 'tx_sow')})
        fields.update({'sv_'+k: o[k] for k in ('x_m', 'y_m', 'z_m', 'clock_s')})
        fields.update(range_status=re.sub(r'(?<!^)(?=[A-Z])', '_', o['status']).lower(),
                      range_component=o['component'] if o['pseudorange_m'] else '',
                      doppler_hz=o['doppler_hz'] if o['pseudorange_m'] else '',
                      unhealthy=o['sat_h1' if bds else 'unhealthy'], ura_index=o.get('ura_index', ''),
                      orbit=o.get('orbit', '').upper(), l1co=o.get('overlay', ''))
        if bds:
            fields.update(lat_deg=e['latitude_deg'], lon_deg=e['longitude_deg'], height_m=e['height_m'])
        for part in ('data', 'pilot'):
            prefix = '' if bds else part + '_'
            state = o[prefix+'state']
            track = [o['component'] if bds else 'GPS-L1C'+part[0].upper(), o[prefix+'segment'],
                     'searching' if state == 'Miss' else state.lower(), o[prefix+'origin'],
                     o['cn0_db_hz' if bds else prefix+'cn0'], o['doppler_hz' if bds else prefix+'hz']]
            if part == 'pilot' and bds:
                track = ['']*6
            for k, v in zip(('component', 'segment', 'state', 'origin', 'cn0_dbhz', 'doppler_hz'), track):
                fields[part+'_'+k] = v
        decided = [f for f in by_segment[o['satellite'], fields['data_segment']]
                   if int(f['decision_sample_exclusive']) <= int(e['sample'])
                   and fields['data_state'] in ('locked', 'weak')]
        fields.update(message(decided, case))
        for key, expected in fields.items():
            require(r[key] == str(expected), (case, i, key, r[key], expected))
        require(bool(r['clock_drift_sps']) == bool(e['ve_mps']) and
                all(bool(r[k]) == bool(e['x_m']) for k in ('lat_deg', 'lon_deg', 'height_m')), (case, i))
    return dict(epochs=len(epochs), observations=len(rows), frames=len(frames), fixes=count,
                exact_fields=len(fields), csv_sha256=digest(path))


def visible(app, name, tree, keys):
    screen = ui.screen(tree)
    with Image.open(app.root/name/'screen.png') as image:
        require(image.size == tuple(tree['viewport']), name)
        for key in keys:
            x, y, w, h = screen[key]['rect']
            require(x >= 0 and y >= 44 and x+w <= image.width+1 and y+h <= image.height-27+1, (name, key))
            crop = image.crop((x, y, x+w, y+h)).convert('L')
            lo, hi = crop.getextrema()
            require(hi-lo > 30, (name, key, lo, hi))


def exercise(app, case, rid, iq, folder):
    rate, offset, _, prns, fixes, sat = CASES[case]
    signal = 'BDS-B1I' if sat[0] == 'C' else 'GPS-L1C'
    path = app.root/case/'epochs.csv'
    proof = json.loads((folder/'summary.json').read_bytes())
    require(proof['passed'] and digest(iq) == proof['iq_sha256'], case)
    if case == 'b1i-fgi-full':
        require(proof['case'] == 'fgi-full' and proof['identical_csv'] == 3 and proof['used_ranges'] == 830,
                'Missing full FGI receiver evidence')
    if case == 'l1c-skydel':
        require(proof['case'] == 'skydel' and proof['identical_csv'] == 3 and
                proof['iq_sha256'] == FGI_L1C[FGI_L1C_IQ][1] and
                proof['frames'] == proof['reference_frames'] == 72 and proof['ranges'] == proof['fixes'] == 0 and
                proof['csv_sha256'] == {name: digest(folder/'parallel'/name) for name in
                                        ('observations.csv', 'epochs.csv', 'frames.csv')}, 'Missing Skydel evidence')
    actions = draft(iq, case) + [ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'),
                                 'component-last', ui.shot('last'), 'component-export', ui.dialog(path)]
    views = app.run(case, actions + command(sat), size=WIDE)
    if case == 'l1c-no-nav':
        require('signal-l1ca-selection' in ui.screen(views['ca']), case)
    require(ui.labels(views['draft'])['config-prn'] == prns, case)
    record = ui.table(app.db)[rid]
    cfg = json.loads(record['settings'])
    require(record['outcome'] == 'Complete' and record['snapshot'] and record['samples']*2 == iq.stat().st_size,
            (case, record['outcome'], record['message']))
    require(cfg['signal'] == signal and cfg['sample_rate_hz'] == rate*1000 and cfg['intermediate_frequency_hz'] == offset, cfg)
    tree = views['final']
    screen, labels = ui.screen(tree), ui.labels(tree)
    panel = screen[case[:3]+'-configuration']
    prn_row = screen['snapshot-prn']
    saved_prns = prn_row.get('text') or next(e['text'] for e in tree['elements']
        if e['path'].startswith(prn_row['path']+'/') and re.fullmatch(r'[CG]\d{2}', e.get('text', '')))
    require(labels['component-satellite'] == sat and panel['label'] == signal and not panel.get('text')
            and saved_prns.split() == [f'{sat[0]}{int(p):02}' for p in prns.split(',')], case)
    require(screen['component-'+sat]['role'] == 'radio' and screen['component-picker']['role'] == 'radiogroup'
            and screen['component-timeline']['role'] == 'slider' and 'config-prn' not in screen, case)
    require(('component-position' in screen) == bool(fixes) and ('component-pilot' in screen) == (sat[0] == 'G'), case)
    # Use the independently checked system time, not the uncorrected receiver clock.
    # FGI is from 2014, before the 2015 and 2016 leap seconds.
    expected = '—'
    if fixes:
        last = ui.read_csv(folder/'parallel/epochs.csv')[-1]
        bds = sat[0] == 'C'
        scale = 'bdt' if bds else 'gps'
        epoch = datetime(2006, 1, 1) if bds else datetime(1980, 1, 6)
        offset = (2 if case == 'b1i-fgi-full' else 4) if bds else 18
        utc = epoch + timedelta(weeks=int(last[scale+'_week']), seconds=-offset,
                                milliseconds=round(float(last[scale+'_sow'])*1000))
        expected = utc.isoformat(' ', timespec='milliseconds')
    require(labels['component-utc'] == expected, (case, expected, labels['component-utc']))
    if case == 'l1c-skydel':
        skydel_labels(labels, sat, '120.000000', 12, 273)
    elif not fixes:
        require(labels['component-nav'] == labels['component-range'] == labels['component-system'] == '—'
                and 'L1CO' in labels['component-pilot'] and labels['component-decoded'] == '0', case)
    visible(app, case, tree, ['component-status', 'component-data', 'component-export', 'component-'+sat, 'cursor-time'])
    return compare(case, folder, path)


def skydel_labels(labels, sat, elapsed, decoded, toi):
    require(labels['component-satellite'] == sat and labels['cursor-time'] == elapsed+' s' and
            labels['component-time-scale'] == 'GPS' and 'L1CO' in labels['component-pilot'] and
            labels['component-status'] == ('Navigation decoded' if decoded else 'Tracking') and
            labels['component-decoded'] == str(decoded) and labels['component-used'] == 'Not used' and
            labels['component-ranges'] == labels['component-fix-count'] == '0' and
            all(labels['component-'+key] == '—' for key in ('receiver', 'system', 'tx', 'range')),
            (elapsed, sat, 'Unexpected timing, ranges or status'))
    if toi is None:
        require(labels['component-nav'] == labels['component-health'] == '—' and
                labels['component-qualification'] == 'Awaiting CNAV-2', (elapsed, sat))
    else:
        prefix = f'CNAV-2 · TOI {toi} · page {toi-266}   {429606+18*(toi-268)}.000 s'
        require(labels['component-nav'].startswith(prefix) and labels['component-health'] == 'Healthy' and
                labels['component-qualification'] == 'Time mismatch', (elapsed, sat, prefix))


def skydel_replay(app):
    # The first twelve frame decisions straddle a 200 ms publication.
    path = app.root/'offline'/'epochs.csv'
    actions = [ui.wait('replay-view-1'), ui.shot('tail')]
    actions += command('23.4 s') + [ui.shot('tracking')] + command('23.6 s') + [ui.shot('waiting')]
    actions += command('G31') + [ui.shot('decoded')] + command('23.8 s') + command('G04') + [ui.shot('all')]
    views = app.run('offline', actions + ['component-export', ui.dialog(path)], size=WIDE)
    for key, sat, elapsed, n, toi in [('tail', 'G04', '120.000000', 12, 273),
                                      ('tracking', 'G04', '23.400000', 0, None),
                                      ('waiting', 'G04', '23.600000', 8, None),
                                      ('decoded', 'G31', '23.600000', 8, 268),
                                      ('all', 'G04', '23.800000', 12, 268)]:
        skydel_labels(ui.labels(views[key]), sat, elapsed, n, toi)
    require(path.read_bytes() == (app.root/'l1c-skydel/epochs.csv').read_bytes(), 'Offline Skydel export')


def replay(app):
    for rid, case in enumerate(STANDARD[:2], 1):
        sat = CASES[case][-1]
        preset = app.root/f'copy-{rid}'/'preset.json'
        views = app.run(f'copy-{rid}', [f'record-{rid}', ui.wait(f'replay-view-{rid}'), 'copy-config',
                                        'save-settings', ui.dialog(preset), 'new-analysis', 'load-settings', ui.dialog(preset)])
        p = json.loads(preset.read_bytes())
        require(p['version'] == 17 and p['receiver'] == json.loads(ui.table(app.db)[rid]['settings']), case)
        require(ui.labels(views['final'])['config-prn'] == CASES[case][3], case)
        tree = app.run(f'select-{rid}', [f'record-{rid}', ui.wait('component-diagnostics')] + command(sat)
                       + command('10.4 s'), size=WIDE)['final']
        require(ui.labels(tree)['cursor-time'] == '10.400000 s' and ui.labels(tree)['component-satellite'] == sat, case)

    for lang in ('en', 'zh'):
        app.run('language-'+lang, ['language-'+lang], settings=True)
        for rid, sat in ((2, 'C06'), (1, 'G28')):
            for size in (COMPACT, WIDE):
                name = f'{lang}-{sat}-{size[0]}'
                steps = (['nav-runs'] if size == COMPACT else []) + [f'record-{rid}', ui.wait(f'replay-view-{rid}')]
                tree = app.run(name, steps, size=size)['final']
                labels = ui.labels(tree)
                require(labels['component-satellite'] == sat and labels['cursor-time'] == '10.400000 s', name)
                require(labels['component-status'] == {('en', 1): 'Tracking', ('zh', 1): '跟踪中',
                                                        ('en', 2): 'Navigation decoded', ('zh', 2): '已解码电文'}[lang, rid], name)
                visible(app, name, tree, ['component-status', 'component-satellite', 'component-data',
                                          'component-timeline', 'component-last', 'component-export', 'cursor-time'])
    # Launch on the last selection without opening any source. Drag to both ends.
    x, y, w, _ = ui.screen(tree)['component-timeline']['rect']
    def drag(a, b):
        return [dict(type=t, x=at, y=y+10) for t, at in [('down', a), ('move', b), ('up', b)]]
    out = app.root/'offline'/'epochs.csv'
    steps = [ui.wait('replay-view-1'), ui.shot('restored')] + drag(x+w/2, x+2) + [ui.shot('first')]
    steps += drag(x+2, x+w-2) + [ui.shot('last'), 'component-export', ui.dialog(out)]
    views = app.run('offline', steps, size=WIDE)
    require([ui.labels(views[k])['cursor-time'] for k in ('restored', 'first', 'last')] ==
            ['10.400000 s', '0.200000 s', '23.000000 s'], 'Timeline endpoints')
    require(all(ui.labels(t)['component-satellite'] == 'G28' for t in views.values()), 'Selected satellite changed')
    require(out.read_bytes() == (app.root/'l1c-motion'/'epochs.csv').read_bytes(), 'Offline GPS export')
    out = app.root/'bds-offline'/'epochs.csv'
    app.run('bds-offline', ['record-2', ui.wait('replay-view-2'), 'component-export', ui.dialog(out)])
    require(out.read_bytes() == (app.root/'b1i-sjtu'/'epochs.csv').read_bytes(), 'Offline BDS export')


def queue(app, gps, bds):
    app.run('english', ['language-en'], settings=True)
    steps = draft(gps, 'l1c-motion') + [ui.wait('component-progress'), 'component-pause', ui.shot('paused')]
    steps += [dict(drop_files=dict(paths=[str(bds)], at=[760, 380])), 'signal-b1i']
    steps += edit('duration', 627) + edit('prn', 6)
    steps += ['start-analysis', ui.wait('queue-open-0'), ui.shot('waiting'), 'cancel', ui.wait('record-2'),
              'record-2', ui.wait('replay-view-2'), 'component-export', ui.dialog(app.root/'queue'/'epochs.csv')]
    views = app.run('queue', steps)
    require(ui.screen(views['paused'])['runs-pause']['help'] == 'Resume analysis', 'Pause')
    require('BDS-B1I' in ui.screen(views['waiting'])['queue-open-0']['label'], 'Queued identity')
    rows = ui.table(app.db)
    require(rows[1]['outcome'] == 'Cancelled' and not rows[1]['snapshot'] and rows[2]['outcome'] == 'Complete',
            [r['outcome'] for r in rows.values()])
    path = app.root/'rerun'/'epochs.csv'
    app.run('rerun', ['record-2', ui.wait('replay-view-2'), 'rerun', ui.wait('record-3'), 'record-3',
                      ui.wait('replay-view-3'), 'component-export', ui.dialog(path)])
    require(path.read_bytes() == (app.root/'queue'/'epochs.csv').read_bytes(), 'Rerun CSV')
    require([(r['satellite'], int(r['sample'])) for r in ui.read_csv(path)] ==
            [('C06', t*6250) for t in (200, 400, 600, 627)], 'Queued PRN and tail')


def tuned(app, case, iq):
    """Follow non-default settings from the editor through replay and export."""
    app.run('english', ['language-en'], settings=True)
    bds = case.startswith('b1i')
    sat = CASES[case][-1]
    actions = draft(iq, case)[:-2] + edit('duration', 627) + edit('prn', int(sat[1:]))
    actions += edit('integration', 3 if bds else 30) + edit('doppler-step', 250 if bds else 25)
    actions += edit('cold-interval-ms', 100) + edit('reacquisition-interval-ms', 150)
    layout = app.run('layout', actions, close=False)['final']
    actions += [ui.reveal_setting(layout, 'config-code-gain')]
    actions += edit('code-gain', 0.2) + edit('cn0-samples', 30) + edit('confirmation', 5)
    actions += ['profile-wide', 'profile-fine', 'config-carrier-aiding'] + edit('pvt-output-rate-ms', 140)
    actions += ['config-hatch', 'config-kalman', 'config-raim', 'config-average-doppler',
                ui.reveal_setting(layout, 'config-parallel-acquisition'), 'config-parallel-acquisition']
    path = app.root/'run'/'epochs.csv'
    actions += ['start-analysis', ui.wait('record-1'), 'record-1', ui.wait('replay-view-1'),
                'component-last', 'component-export', ui.dialog(path)] + command('0.42 s')
    views = app.run('run', actions)
    controls = ui.screen(views['final'])
    record = ui.table(app.db)[1]
    cfg = json.loads(record['settings'])
    require(record['outcome'] == 'Complete' and record['samples'] == 627*6250, (case, record['message']))
    require(cfg['prn'] == int(sat[1:]) and cfg['profile_grid'] == 'wide_fine' and cfg['pvt_output_rate_ms'] == 140
            and cfg['acquisition_window_ms'] == (3 if bds else 30) and cfg['doppler_step_hz'] == (250 if bds else 25)
            and cfg['cold_interval_ms'] == 100 and cfg['reacquisition_interval_ms'] == 150 and cfg['cn0_samples'] == 30
            and cfg['component_tuning']['code_gain'] == 0.2 and cfg['component_tuning']['confirmation'] == 5
            and not cfg['carrier_aiding'] and not cfg['enable_raim'] and cfg['enable_kalman']
            and not cfg['enable_carrier_smoothing'] and not cfg['average_doppler_over_pvt_epoch']
            and not cfg['parallel_acquisition'] and cfg['parallel_tracking'], cfg)
    require('component-data-profile' in controls and ('component-pilot-profile' in controls) != bds
            and 'snapshot-profile' in controls and 'config-hatch' not in controls, case)
    rows = ui.read_csv(path)
    require([int(r['sample']) for r in rows] == [t*6250 for t in (140, 280, 420, 560, 627)], case)
    for r in rows[:-1]:
        require(r['satellite'] == sat and not r['x_m'] and float(r['profile_step_chips']) == .05, case)
        for key in ('data_profile', 'pilot_profile'):
            taps = list(map(float, r[key].split()))
            if bds and key == 'pilot_profile':
                require(not taps, case)
            else:
                require(len(taps) == 61 and 0 <= min(taps) < max(taps) == 1, (case, key, r['sample']))
    preset, export = (app.root/'restart'/name for name in ('preset.json', 'epochs.csv'))
    actions = [ui.wait('replay-view-1'), ui.shot('restored'), 'component-export', ui.dialog(export),
               'copy-config', 'save-settings', ui.dialog(preset), 'new-analysis', 'load-settings', ui.dialog(preset)]
    views = app.run('restart', actions)
    require(ui.labels(views['restored'])['cursor-time'] == '0.420000 s' and export.read_bytes() == path.read_bytes(), case)
    saved = json.loads(preset.read_bytes())
    require(saved['version'] == 17 and saved['receiver'] == cfg and
            ui.labels(views['final'])['config-pvt-output-rate-ms'] == '140', case)
    # With the same input and tuning a deliberately unreachable lock threshold
    # must also suppress every measured tap, including at a short final epoch.
    rejected = app.root/'threshold'/'epochs.csv'
    actions = ['record-1', ui.wait('replay-view-1'), 'copy-config', ui.reveal_setting(layout, 'config-min-cn0')]
    actions += edit('min-cn0', 80) + ['start-analysis', ui.wait('record-2'), 'record-2', ui.wait('replay-view-2'),
                                     'component-export', ui.dialog(rejected)]
    app.run('threshold', actions)
    dropped = ui.read_csv(rejected)
    require(json.loads(ui.table(app.db)[2]['settings']) == dict(cfg, min_cn0=80) and
            [r['sample'] for r in dropped] == [r['sample'] for r in rows] and
            all(not any(r[k] for k in ('data_origin', 'pilot_origin', 'data_profile', 'pilot_profile', 'x_m'))
                for r in dropped), (case, 'lock threshold'))

    # Use all satellites and the full recording so Kalman sees genuine fixes.
    # Compare to the independently checked, unfiltered receiver at every epoch.
    filtered = app.root/'kalman'/'epochs.csv'
    actions = draft(iq, case)[:-2] + [ui.reveal_setting(layout, 'config-kalman'), 'config-kalman',
                                     'config-parallel-acquisition', 'start-analysis', ui.wait('record-3'),
                                     'record-3', ui.wait('replay-view-3'), 'component-export', ui.dialog(filtered)]
    app.run('kalman', actions)
    flags = json.loads(ui.table(app.db)[3]['settings'])
    require(flags['enable_kalman'] and not flags['parallel_acquisition'] and flags['parallel_tracking'], case)
    baseline = iq.parent/'parallel'
    epochs = {r['sample']: r for r in ui.read_csv(baseline/'epochs.csv')}
    changed = set()
    for r, obs in zip(ui.read_csv(filtered), ui.read_csv(baseline/'observations.csv'), strict=True):
        e = epochs[r['sample']]
        require(all(r[k] == obs[k] for k in ('sample', 'satellite', 'pseudorange_m', 'used')) and
                all(r[k] == e[k] for k in ('available', 'receiver_sow', 'gdop', 'rms_m')) and
                bool(r['x_m']) == bool(e['x_m']) and bool(r['ve_mps']) == bool(e['ve_mps']),
                (case, 'filter changed measurements or coverage', r['epoch']))
        if r['x_m'] != e['x_m']:
            require(r['ve_mps'], (case, 'filter without velocity'))
            changed.add(r['sample'])
    require(changed, (case, 'no filtered position'))
    after = ui.table(app.db)[1]
    require(all(record[k] == after[k] for k in ('settings', 'snapshot')), 'Tuned run changed')
    return dict(epochs=len(rows), satellite=sat, csv_sha256=digest(path), filtered_changes=len(changed),
                threshold_epochs=len(dropped))


def fgi_replay(app):
    path = app.root/'offline'/'epochs.csv'
    actions = [ui.wait('replay-view-1'), ui.shot('tail')]
    actions += command('24.8 s') + command('C14') + [ui.shot('meo')]
    actions += command('48 s') + command('C07') + [ui.shot('reacquired')] + command('C13') + [ui.shot('unhealthy')]
    views = app.run('offline', actions + ['component-export', ui.dialog(path)], size=WIDE)
    for key, sat, elapsed, status, health in [
        ('tail', 'C11', '61.374464', 'Qualified', 'Healthy   URA 0   MEO'),
        ('meo', 'C14', '24.800000', 'Qualified', 'Healthy   URA 0   MEO'),
        ('reacquired', 'C07', '48.000000', 'Awaiting time', '—'),
        ('unhealthy', 'C13', '48.000000', 'Unhealthy', 'Unhealthy   URA 0'),
    ]:
        labels = ui.labels(views[key])
        used = status == 'Qualified'
        require(labels['component-satellite'] == sat and labels['cursor-time'] == elapsed+' s' and
                labels['component-system'].startswith('421   ') and labels['component-health'] == health and
                labels['component-qualification'] == status and (labels['component-range'] != '—') == used and
                labels['component-used'] == ('Used in fix' if used else 'Not used'), (key, sat))
    require(path.read_bytes() == (app.root/'b1i-fgi-full/epochs.csv').read_bytes(), 'Offline FGI export')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('binary', 'results', 'out'):
        parser.add_argument('--'+key, type=Path, required=True)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--sky', type=Path)
    mode.add_argument('--skydel', type=Path)
    mode.add_argument('--fgi', action='store_true')
    args = parser.parse_args()
    out = fresh_directory(args.out)
    binary = args.binary.resolve(strict=True)
    report = dict(binary_sha256=digest(binary), cases={}, failures={})
    app = ui.Desktop(out/'workbench', binary, report)
    # Only rename links in our private directory when taking IQ offline.
    inputs = out/'iq'
    inputs.mkdir()
    cases = ('l1c-skydel',) if args.skydel else ('b1i-fgi-full',) if args.fgi else STANDARD
    for name in cases:
        if name == 'l1c-no-nav':
            continue
        source = args.skydel or args.results/name/f'{name[:3]}.iq'
        (inputs/f'{name}.iq').symlink_to(source.resolve(strict=True))
    try:
        app.run('english', ['language-en'], settings=True)
        for rid, name in enumerate(cases, 1):
            iq = args.sky if name == 'l1c-no-nav' else inputs/f'{name}.iq'
            report['cases'][name] = exercise(app, name, rid, iq, args.results/name)
        inputs.rename(out/'offline-iq')
        if args.skydel:
            before = ui.table(app.db)[1]
            skydel_replay(app)
            after = ui.table(app.db)[1]
            require(all(before[k] == after[k] for k in ('settings', 'snapshot')), 'Skydel record changed')
        elif args.fgi:
            fgi_replay(app)
        else:
            replay(app)
    except Exception:
        report['failures']['replay'] = traceback.format_exc()
        traceback.print_exc()
    if args.sky:
        for case in STANDARD[:2]:
            name = 'tuned-'+case
            try:
                report['cases'][name] = tuned(ui.Desktop(out/name, binary, report), case,
                                               args.results/case/f'{case[:3]}.iq')
            except Exception:
                report['failures'][name] = traceback.format_exc()
                traceback.print_exc()
        try:
            queue(ui.Desktop(out/'jobs', binary, report), args.results/'l1c-motion/l1c.iq', args.results/'b1i-sjtu/b1i.iq')
        except Exception:
            report['failures']['jobs'] = traceback.format_exc()
            traceback.print_exc()
    report['passed'] = not report['failures'] and digest(binary) == report['binary_sha256']
    ui.save(out/'summary.json', report)
    return int(not report['passed'])


if __name__ == '__main__':
    raise SystemExit(main())
