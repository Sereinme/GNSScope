"""Change one limit at a time on the full LabSat 4 L2C and L5 recordings."""
import argparse
from importlib import import_module
import json
from pathlib import Path
import traceback

from qa_common import digest, fresh_directory, require

ui = import_module('check-l5-workbench')
FIELDS = {
    'tracking-power': ('min_tracking_power', 6, '×'),
    'range-cn0': ('min_range_cn0_dbhz', 25, 'dB-Hz'),
    'fix-satellites': ('min_fix_satellites', 4, ''),
    'velocity-residual': ('max_velocity_residual_mps', 10, 'm/s'),
}


def readouts(tree, key):
    prefix = ui.screen(tree)[key]['path'] + '/'
    return [e['text'] for e in tree['elements'] if e['path'].startswith(prefix) and 'text' in e]


def collect(app, recording, band):
    # This recording broadcasts unhealthy L5. Keep research explicit in every
    # L5 run so that we can test the gates downstream of health admission.
    l5 = band == 'l5'
    policy = 'research' if l5 else 'strict'
    app.run('english', ['language-en'], settings=True)
    ui.create(app, recording, band, 1, policy)
    layout = app.run('layout', ['record-1', ui.wait('replay-view-1'), 'copy-config'], close=False)['final']
    original = app.root / band / 'epochs.csv'
    baseline = ui.read_csv(original)
    defaults = json.loads(ui.table(app.db)[1]['settings'])
    require('cnav_quality' not in defaults, 'Default encoding changed')
    results = {'default': baseline}
    # L5 has six qualified PRNs but retains only five after screening. L2C
    # has eight. Exercise both post-solver rejection and insufficient input.
    edits = [('tracking-power', 100), ('range-cn0', 50), ('fix-satellites', 6 if l5 else 9),
             ('velocity-residual', 0.1 if l5 else 0.02)]
    for rid, (field, value) in enumerate(edits, 2):
        path = app.root / field / 'epochs.csv'
        actions = ['record-1', ui.wait('replay-view-1'), 'copy-config',
                   ui.reveal_setting(layout, 'config-'+field), 'config-' + field,
                   dict(type='key', name='a', cmd=True), dict(type='type', text=str(value)),
                   ui.shot('edit'), 'start-analysis', ui.wait(f'record-{rid}'), f'record-{rid}',
                   ui.wait(f'replay-view-{rid}'), ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(path)]
        views = app.run(field, actions)
        draft, saved = (ui.labels(views[key]) for key in ('edit', 'final'))
        expected = {key: value if f == field else default for f, (key, default, _) in FIELDS.items()}
        row = ui.table(app.db)[rid]
        cfg = json.loads(row['settings'])
        require(row['outcome'] == 'Complete' and row['samples'] * 2 == recording.stat().st_size
                and cfg == dict(defaults, cnav_quality=expected),
                f'{band} {field} run differs from its draft')
        card = readouts(views['edit'], 'draft-cnav-quality')
        for name, (key, _, unit) in FIELDS.items():
            text = f'{expected[key]} {unit}'.rstrip()
            require(draft['config-' + name] == str(expected[key]) and text in card
                    and readouts(views['final'], 'snapshot-' + name)[-1] == text
                    and 'config-' + name not in saved, f'Incorrect {name} editor, summary or snapshot')
        rows = results[field] = ui.read_csv(path)
        require({r['sample'] for r in rows} == {r['sample'] for r in baseline}, 'Publication times changed')
        if l5:
            require(all(r['l5_health_policy'] == policy and r['research_only'] == 'true' for r in rows),
                    'Lost research label')

    # Reopen the last record in a new process, preserve its preset and rerun
    # from the immutable record. Desktop.run also hashes every prior row.
    last = len(edits) + 1
    reopen = [f'record-{last}', ui.wait(f'replay-view-{last}')]
    preset = app.root / 'preset' / 'limits.json'
    views = app.run('preset', [*reopen, 'copy-config', 'save-settings',
                               ui.dialog(preset), 'new-analysis', 'load-settings', ui.dialog(preset)])
    settings = json.loads(preset.read_bytes())
    original_cfg = json.loads(ui.table(app.db)[last]['settings'])
    require(settings['version'] == (7 if l5 else 6) and settings['receiver'] == original_cfg, 'Wrong preset')
    restored = ui.labels(views['final'])
    for name, (key, _, _) in FIELDS.items():
        require(float(restored['config-' + name]) == original_cfg['cnav_quality'][key], f'Preset lost {name}')
    if l5:
        ui.check_policy(views['final'], policy, editing=True)
    rerun = app.root / 'again' / 'epochs.csv'
    record = f'record-{last + 1}'
    app.run('again', [*reopen, 'rerun', ui.wait(record), record, ui.wait(f'replay-view-{last + 1}'),
                      ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(rerun)])
    prior = app.root / edits[-1][0] / 'epochs.csv'
    require(json.loads(ui.table(app.db)[last + 1]['settings']) == original_cfg and rerun.read_bytes() == prior.read_bytes(),
            'Rerun changed settings or CSV')
    return results


def compare(runs, band):
    baseline = runs['default']
    l5 = band == 'l5'
    lock = 'q5_locked' if l5 else 'cm_locked'

    def locks(rows):
        return {(r['sample'], r['prn']) for r in rows if r[lock] == 'true'}

    require(locks(runs['tracking-power']) < locks(baseline), 'No weaker channel filtered')
    if not l5:
        # On the LabSat capture G29 starts a new arc less than 60 ms before
        # these publications. Three complete CM symbols are still required.
        rows = {int(r['epoch']): r for r in runs['tracking-power'] if r['prn'] == '29'}
        for epoch in [309, 417, 441, 485]:
            require(epoch not in rows, ('Premature CM reacquisition', epoch))
            require(rows[epoch + 1][lock] == 'true' and
                    int(rows[epoch + 1]['segment']) == int(rows[epoch - 1]['segment']) + 1,
                    ('Missing confirmed CM reacquisition', epoch + 1))
    fixed = ['sample', 'prn', lock, 'frames', 'cn0_dbhz', 'doppler_hz', 'ephemeris']
    if l5:
        fixed.extend(['l1_healthy', 'l5_healthy', 'l5_health_policy'])
    for field in ('range-cn0', 'fix-satellites', 'velocity-residual'):
        rows = runs[field]
        require(len(rows) == len(baseline) and all(a[k] == b[k] for a, b in zip(baseline, rows) for k in fixed),
                f'{field} affected tracking, timing or navigation')
    ranges = runs['range-cn0']
    require(all(bool(b['pseudorange_m']) == (bool(a['pseudorange_m']) and float(a['cn0_dbhz']) >= 50)
                for a, b in zip(baseline, ranges)), 'Incorrect C/N₀ filtering')
    require(0 < sum(bool(r['pseudorange_m']) for r in ranges) < sum(bool(r['pseudorange_m']) for r in baseline),
            'Range threshold did not separate observations')
    if l5:
        require(all(r['range_status'] == 'quality_or_time' for r in ranges if r['ephemeris'] == 'true'
                    and not r['pseudorange_m']), 'Filtered ranges lost their reason')
    for a, b in zip(baseline, runs['fix-satellites']):
        require(a['pseudorange_m'] == b['pseudorange_m'] and not b['n_sats'] and not b['gps_sow']
                and not b['vx_mps'] and b['used'] != 'true', 'Satellite limit changed measurements or published a fix')
        if a['n_sats']:
            require(b['status'] == ('rejected' if l5 else 'insufficient'), 'Wrong satellite count diagnosis')
    rejected = {r['sample'] for r in baseline if r['residual_mps'] and
                (abs(float(r['residual_mps'])) >= 0.1 if l5 else abs(float(r['residual_mps'])) > 0.02)}
    velocity = {'vx_mps', 'vy_mps', 'vz_mps', 'east_mps', 'north_mps', 'up_mps', 'clock_drift_sps', 'residual_mps'}
    for a, b in zip(baseline, runs['velocity-residual']):
        require(all(b[k] == ('' if k in velocity and a['sample'] in rejected else v) for k, v in a.items()),
                f'Velocity filtering mismatch at {a["sample"]}')
    require(rejected and any(r['vx_mps'] for r in runs['velocity-residual']), 'No velocity discrimination')
    return {name: dict(locks=len(locks(rows)), ranges=sum(bool(r['pseudorange_m']) for r in rows),
                       fixes=len({r['sample'] for r in rows if r['n_sats']}),
                       velocities=len({r['sample'] for r in rows if r['vx_mps']})) for name, rows in runs.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('binary', 'out', 'l2c', 'l5'):
        parser.add_argument('--' + name, type=Path, required=True)
    args = parser.parse_args()
    out = fresh_directory(args.out)
    binary = args.binary.resolve(strict=True)
    report = dict(binary_sha256=digest(binary), failures={}, checks={})
    for band in ('l2c', 'l5'):
        try:
            app = ui.Desktop(out / band, binary, report)
            runs = collect(app, getattr(args, band).resolve(strict=True), band)
            report['checks'][band] = compare(runs, band)
        except Exception:
            report['failures'][band] = traceback.format_exc()
            traceback.print_exc()
    report['passed'] = not report['failures'] and digest(binary) == report['binary_sha256']
    ui.save(out / 'summary.json', report)
    return int(not report['passed'])


if __name__ == '__main__':
    raise SystemExit(main())
