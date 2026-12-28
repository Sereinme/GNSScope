"""Edit all default numeric fields and switches in the macOS workbench and process a short silent input.

Use a new --out folder beneath target/qa and a new --input-dir beneath data/qa.
This exercises the path from editing through submission and replay. Use the real
recording checks in docs/qa.md to measure the effects of individual controls.
"""
import argparse
from importlib import import_module
import json
from pathlib import Path

from qa_common import digest, save

ui = import_module('check-l5-workbench')
edit = import_module('check-cnav-tuning').edit
SWITCHES = {
    'hatch': 'enable_carrier_smoothing', 'kalman': 'enable_kalman',
    'raim': 'enable_raim', 'integer-ms': 'enable_integer_ms_ambiguity_resolution',
    'average-doppler': 'average_doppler_over_pvt_epoch', 'carrier-aiding': 'carrier_aiding',
    'parallel-acquisition': 'parallel_acquisition', 'parallel-tracking': 'parallel_tracking',
    'rinex-adjacent': 'auto_discover_colocated_nav', 'rinex-env': 'use_rinex_nav_environment',
}
BANDS = ['l1ca', 'l1c', 'l2c', 'l5', 'b1i']


def values(band):
    i = BANDS.index(band)
    fields = {
        'sample-rate': ('sample_rate_hz', [4092, 12276, 12276, 32736, 12276][i]),
        'intermediate-frequency': ('intermediate_frequency_hz', -125000),
        'duration': ('duration_ms', 421), 'prn': ('prn', 7),
        'integration': ('acquisition_window_ms', [5, 30, 60, 16, 4][i]),
        'threshold': ('acquisition_threshold', 21), 'doppler-max': ('doppler_max_hz', 500),
        'doppler-step': ('doppler_step_hz', [100, 25, 10, 250, 125][i]),
        'cold-interval-ms': ('cold_interval_ms', [600, 500, 1600, 3000, 500][i]),
        'reacquisition-interval-ms': ('reacquisition_interval_ms', [300, 100, 640, 2000, 100][i]),
        'prns-per-scan': ('prns_per_scan', 2), 'cn0-samples': ('cn0_samples', 12),
        'cn0-alpha': ('cn0_alpha', 0.33), 'min-cn0': ('min_cn0', 15),
        'pvt-output-rate-ms': ('pvt_output_rate_ms', 140),
    }
    if band in ['l2c', 'l5']:
        fields.update({
            'code-gain': ('cnav_tuning.dll_gain', 0.15),
            'carrier-gain': ('cnav_tuning.carrier_gain', 0.44),
            'tap-radius': ('cnav_tuning.tap_radius_samples', 2),
            'coherence': ('cnav_admission.min_coherence', 0.72),
            'tracking-power': ('cnav_quality.min_tracking_power', 9),
            'range-cn0': ('cnav_quality.min_range_cn0_dbhz', 32),
            'fix-satellites': ('cnav_quality.min_fix_satellites', 6),
            'velocity-residual': ('cnav_quality.max_velocity_residual_mps', 4),
        })
        if band == 'l2c':
            fields['confirmation'] = ('cnav_admission.confirmation', 5)
        else:
            fields['loss-periods'] = ('cnav_admission.loss_periods', 2)
    else:
        fields['spacing-chips'] = ('spacing_chips', 0.15)
        fields['min-pll-lock'] = ('min_pll_lock', 0.8)
        if band == 'l1ca':
            fields.update({'dll-bandwidth': ('dll_bandwidth_hz', 2.5),
                           'pll-bandwidth': ('pll_bandwidth_hz', 35),
                           'probation-epochs': ('probation_epochs', 5)})
        else:
            fields.update({'code-gain': ('component_tuning.code_gain', 0.2),
                           'carrier-gain': ('component_tuning.carrier_gain', 0.4),
                           'confirmation': ('component_tuning.confirmation', 6),
                           'loss-periods': ('component_tuning.loss_periods', 2),
                           'tracking-power': ('component_tuning.min_power', 9)})
    return fields


def switches(tree):
    def nodes(n):
        yield n
        for child in n.get('children', []):
            yield from nodes(child)
    return {n['key'][7:]: 'checked' in n['states'] for n in nodes(tree['accessibility'])
            if n.get('key', '').startswith('config-') and n['key'][7:] in SWITCHES}


def verify(app, iq, band):
    fields = values(band)
    flags = [name for name in SWITCHES if band == 'l1ca' or name not in ('integer-ms', 'rinex-adjacent', 'rinex-env')]
    actions = ['new-analysis', 'choose-data', ui.dialog(iq)]
    if band != 'l1ca':
        actions += ['signal-' + band]
    actions += [ui.wait(band + '-configuration'), 'format-int8', ui.shot('defaults')]
    for field, (_, value) in fields.items():
        actions += edit(field, value)
    actions += ['config-' + name for name in flags] + ['profile-wide', ui.shot('edited')]
    actions += ['start-analysis', dict(type='mark', key='record-1', wait_s=30), 'record-1',
                dict(type='mark', key='replay-view-1', wait_s=30)]
    trees = app.run('process', actions, size=(1568, 2000))
    before, after = (ui.screen(trees[k]) for k in ('defaults', 'edited'))
    assert not after['start-analysis']['inert'] and 'draft-error' not in after
    expected = {name for name, item in before.items() if name.startswith('config-') and item['role'] == 'textbox'}
    assert expected == {'config-' + name for name in fields}
    original = switches(trees['defaults'])
    changed = switches(trees['edited'])
    assert original.keys() == changed.keys() == set(flags)
    row, = ui.table(app.db).values()
    saved = json.loads(row['settings'])
    source = json.loads(row['source'])['File']
    assert source['format'] == 'Int8' and Path(source['path']) == iq
    assert row['outcome'] == 'Complete' and row['samples'] == fields['sample-rate'][1] * 421, row['message']
    assert saved.get('signal', 'GPS-L1CA') == ('BDS-' if band == 'b1i' else 'GPS-') + band.upper()
    assert saved['profile_grid'] == 'wide' and 'l5_health_policy' not in saved
    for key, (path, value) in fields.items():
        assert float(before['config-' + key]['text']) != value == float(after['config-' + key]['text']), key
        actual = saved
        for part in path.split('.'):
            actual = actual[part]
        assert actual == value * (1000 if key == 'sample-rate' else 1), (key, actual, value)
    for name in flags:
        assert original[name] != changed[name] == saved[SWITCHES[name]], name
    actions = ['record-1', ui.wait('replay-view-1')]
    if band == 'l1ca':
        epochs = json.loads(row['snapshot'])['epochs']
        assert len(epochs) == 421
        for i, epoch in enumerate(epochs):
            assert epoch['start_sample'] == 4092 * i and epoch['samples'] == 4092
    else:
        prefix = 'l2c-' if band in ('l2c', 'l5') else 'component-'
        for step in range(4):
            actions += [prefix + ('first' if not step else 'next'), ui.shot(f'time-{step}')]
    views = app.run('reopen', actions + ['copy-config', ui.wait(band + '-configuration')], size=(1568, 2000))
    if band != 'l1ca':
        for i, ms in enumerate((140, 280, 420, 421)):
            cursor = ui.labels(views[f'time-{i}'])['cursor-time']
            assert round(float(cursor.split()[0]) * 1000, 3) == ms, (band, cursor)
    restored = ui.screen(views['final'])
    assert switches(views['final']) == changed and 'profile-wide-selection' in restored
    for key, (_, value) in fields.items():
        assert float(restored['config-' + key]['text']) == value, key
    return dict(fields=len(fields), switches=len(flags), samples=row['samples'], grid=saved['profile_grid'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--input-dir', type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    exe = args.binary.resolve(strict=True)
    inputs = args.input_dir.resolve()
    assert Path.cwd() / 'data/qa' in inputs.parents and Path.cwd() / 'target/qa' in out.parents
    out.mkdir(parents=True)
    inputs.mkdir(parents=True)
    iq = inputs / 'silent.dat'
    with iq.open('xb') as f:
        f.truncate(2 * 32736 * 500)
    report = dict(binary=digest(exe), input_sha256=digest(iq), cases={})
    for band in BANDS:
        case = verify(ui.Desktop(out / band, exe, report), iq, band)
        report['cases'][band] = case
        print(band, case, flush=True)
    assert sum(c['fields'] for c in report['cases'].values()) == 112
    assert sum(c['switches'] for c in report['cases'].values()) == 38
    assert digest(exe) == report['binary'] and digest(iq) == report['input_sha256']
    save(out / 'summary.json', report)
