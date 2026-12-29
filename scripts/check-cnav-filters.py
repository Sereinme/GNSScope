"""Check optional CNAV fits against unfiltered IQ replays and moving L5 truth."""
import argparse
from collections import Counter
from importlib import import_module
from itertools import groupby
import json
import math
from pathlib import Path
import traceback

from qa_common import digest, fresh_directory, require

ui = import_module('check-l5-workbench')


def audit(app, recording, band, truth=None):
    fifth = band == 'l5'
    app.run('english', ['language-en'], settings=True)
    ui.create(app, recording, band, 1)
    layout = app.run('layout', ['record-1', ui.wait('replay-view-1'), 'copy-config'], close=False)['final']
    baseline = ui.read_csv(app.root/band/'epochs.csv')
    output = app.root/'filters'/'filtered.csv'
    views = app.run('filters', ['record-1', ui.wait('replay-view-1'), 'copy-config',
                                ui.reveal_setting(layout, 'config-hatch'), 'config-hatch', 'config-kalman',
                                'start-analysis', ui.wait('record-2'), 'record-2', ui.wait('replay-view-2'),
                                ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(output)])
    cfg = json.loads(ui.table(app.db)[2]['settings'])
    require(cfg['enable_carrier_smoothing'] and cfg['enable_kalman'] and cfg['enable_raim']
            and 'l5_health_policy' not in cfg, 'Unexpected filter settings or health policy')
    filtered = ui.read_csv(output)
    require(len(baseline) == len(filtered) and 'selected_pvt' not in baseline[0], 'Unexpected CSV shape')
    fixed = ['sample', 'prn', 'status', 'frames', 'message_type', 'cn0_dbhz', 'doppler_hz', 'symbol_sample',
             'pseudorange_m', 'used', 'n_sats', 'ephemeris', 'receiver_sow', 'receiver_week']
    if fifth:
        fixed += ['l1_healthy', 'l5_healthy', 'range_status', 'l5_health_policy', 'research_only']
    for raw, row in zip(baseline, filtered):
        require(None not in row and None not in row.values() and all(row[k] == raw[k] for k in fixed),
                ('Filter changed measurement admission', row['epoch'], row['prn']))
        for old, new in [('x_m', 'x_m'), ('y_m', 'y_m'), ('z_m', 'z_m'), ('clock_bias_s', 'bias_s'),
                         ('residual_rms_m', 'rms_m')]:
            require(raw[old] == row['raw_'+new], ('Raw WLS mismatch', row['epoch'], old))

    history = Counter()
    errors = []
    prev = False
    epochs = []
    for sample, group in groupby(filtered, lambda r: int(r['sample'])):
        rows = list(group)
        e = rows[0]
        epochs.append(e)
        solved = bool(e['x_m'])
        if truth is not None:
            ref = truth[sample]
            require(sum(bool(r['pseudorange_m']) for r in rows) == int(ref['qualified']) and
                    int(e['n_sats'] or '0') == int(ref['used']), 'Truth coverage mismatch')
        if not solved:
            require(not any(e[k] for k in ['selected_pvt', 'hatch_x_m', 'gps_sow', 'vx_mps']), 'Bridged outage')
            prev = False
            continue
        history['fixes'] += 1
        require(e['selected_pvt'] == 'Kalman' and e['vx_mps'], 'Missing filtered solution')
        residual = [float(r['residual_m']) for r in rows if r['used'] == 'true']
        require(len(residual) == int(e['n_sats']) and math.isclose(float(e['residual_rms_m']),
                math.sqrt(sum(r*r for r in residual)/len(residual)), abs_tol=1e-7), 'Invalid satellite residuals')
        if e['hatch_x_m']:
            history['hatch'] += 1
            require(prev and e['residual_rms_m'] == e['hatch_rms_m'] and
                    float(e['hatch_rms_m']) <= float(e['raw_rms_m'])+2, 'Wrong WLS input to Kalman')
            history['changed'] += e['x_m'] != e['hatch_x_m'] != e['raw_x_m']
        if not prev:
            history['starts'] += 1
            require(all(e[k+'_m'] == e['raw_'+k+'_m'] for k in 'xyz'), 'Filter state survived an outage')
        prev = True
        if truth is not None:
            errors.append([math.dist([float(e[p+k+'_m'+unit]) for k in 'xyz'],
                                     [float(ref[p+k]) for k in 'xyz']) for p, unit in [('', ''), ('v', 'ps')]] +
                          [abs((int(e['gps_week'])-int(ref['week']))*604800 +
                               (float(e['gps_sow'])-float(ref['sow'])))*1e9])
    if fifth and truth is None:
        require(not history and all(not e['pseudorange_m'] for e in filtered), 'Unhealthy L5 produced a range')
    else:
        require(history['changed'] > 0 and history['hatch'] > 0, 'No distinct candidate fits')
    if truth is not None:
        maximum = [max(col) for col in zip(*errors)]
        require(len(epochs)==len(truth) and history['starts'] >= 2 and len(maximum)==3 and
                all(x < bound for x, bound in zip(maximum, [1., .2, 5.])), (history, maximum))
    labels = ui.labels(views['final'])
    last = epochs[-1]
    require(labels.get('cnav-selected', '') == last['selected_pvt'], 'Wrong selection on screen')
    for key in ['raw', 'hatch']:
        expected = '   '.join(f'{float(last[key+"_"+k+"_m"]):.3f}' for k in 'xyz') if last[key+'_x_m'] else ''
        require(labels.get('cnav-'+key, '') == expected, 'Wrong candidate on screen')
    replay = app.root/'replay'/'filtered.csv'
    app.run('replay', [ui.wait('replay-view-2'), 'l2c-first', 'l2c-last', 'l2c-export', ui.dialog(replay)])
    require(replay.read_bytes() == output.read_bytes(), 'Filter replay changed exported data')
    return dict(epochs=len(epochs), rows=len(filtered), counts=history, sha256=digest(output),
                max_m_mps_ns=maximum if truth is not None else None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['binary', 'l2c', 'l5', 'out', 'healthy-iq', 'truth']:
        parser.add_argument('--'+name, type=Path, required=True)
    args = parser.parse_args()
    out = fresh_directory(args.out)
    binary = args.binary.resolve(strict=True)
    report = dict(binary_sha256=digest(binary), checks={}, failures={})
    truth = {int(r['sample']):r for r in ui.read_csv(args.truth)}
    for name, iq, band, ref in [('l2c', args.l2c, 'l2c', None), ('l5', args.l5, 'l5', None),
                                ('moving', args.healthy_iq, 'l5', truth)]:
        try:
            report['checks'][name] = audit(ui.Desktop(out/name, binary, report), iq.resolve(strict=True), band, ref)
        except Exception:
            report['failures'][name] = traceback.format_exc()
            traceback.print_exc()
    report['passed'] = not report['failures'] and digest(binary) == report['binary_sha256']
    ui.save(out/'summary.json', report)
    return int(not report['passed'])


if __name__ == '__main__':
    raise SystemExit(main())
