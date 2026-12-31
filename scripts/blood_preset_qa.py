#!/usr/bin/env python3
"""Exercise receiver preset migration, including round trips through a real Rune desktop build."""

import argparse
from copy import deepcopy
from importlib import import_module
import json
import os
from pathlib import Path
import subprocess
import tempfile

from blood_desktop_qa import fixture
from blood_qa import ROOT, require


def examples():
    """Handwritten files exercise serde defaults and extension markers independently of Blood."""
    for v in range(1, 20):
        r = {}
        p = dict(version=v, int16=False, receiver=r)
        if v in (1, 2, 4, 18, 19):
            if v == 2:
                p.update(real=True, int16=True)
                r.update(intermediate_frequency_hz=-1100000, doppler_step_hz=135, acquisition_window_ms=40)
            if v == 4:
                p.update(ls4=True)
            if v == 18:
                r.update(gps_week_rollover_reference=0, enable_integer_ms_ambiguity_resolution=True)
            if v == 19:
                r.update(recording_time={'Date': '2026-07-01'}, initial_position_lla_deg_m=[41.2, 1.91, 62.5])
        elif v in (12, 17):
            old = v == 12
            r.update(signal='GPS-L1C' if old else 'BDS-B1I', auto_discover_colocated_nav=False,
                     prn=0, component_prns=5 if old else 1 | 1 << 62, sample_rate_hz=10230000,
                     acquisition_threshold=17, doppler_max_hz=5000, doppler_step_hz=50 if old else 125,
                     pvt_output_rate_ms=200, acquisition_window_ms=20 if old else 3,
                     cold_interval_ms=600, reacquisition_interval_ms=399, parallel_acquisition=True,
                     parallel_tracking=True, min_cn0=8, min_pll_lock=.45, spacing_chips=.25,
                     cn0_samples=33, cn0_alpha=.7, profile_grid='fine')
            if not old:
                r.update(component_tuning=dict(code_gain=.22, carrier_gain=.42, min_power=9, confirmation=6, loss_periods=1))
        else:
            research = v in (5, 7, 9, 11, 14, 16)
            l5 = research or v == 15
            r.update(signal='GPS-L5' if l5 else 'GPS-L2C', auto_discover_colocated_nav=False, prn=0,
                     duration_ms=0, has_cnav_search=True, sample_rate_hz=30690000 if l5 else 10230000,
                     pvt_output_rate_ms=200, doppler_max_hz=5000, doppler_step_hz=500 if l5 else 25,
                     acquisition_threshold=4 if l5 else 17, cold_interval_ms=5000 if l5 else 11520)
            if research:
                r['l5_health_policy'] = 'l1_reference' if v in (7, 11, 16) else 'research'
            if v in (6, 7, 10, 11, 15, 16):
                r.update(cnav_quality=dict(min_tracking_power=7.5, min_range_cn0_dbhz=26,
                                           min_fix_satellites=5, max_velocity_residual_mps=.8))
            if v >= 8:
                r.update(cnav_tuning=dict(dll_gain=.19, carrier_gain=.49, tap_radius_samples=2),
                         prn=28, duration_ms=401, acquisition_window_ms=8 if l5 else 60,
                         reacquisition_interval_ms=1000 if l5 else 320, cn0_alpha=.45)
            if v >= 13:
                r.update(cnav_admission=dict(min_coherence=.65, confirmation=5, loss_periods=2 if l5 else 1),
                         cn0_samples=17, min_cn0=13, pvt_output_rate_ms=140, profile_grid='wide', prns_per_scan=7)
                p.update(int16=True)
        yield str(v), p
    for packed in [False, True]:
        yield 'cm-' + str(packed), dict(version=4 if packed else 1, int16=False, ls4=packed,
                                        receiver=dict(signal='GPS-L2CM', prn=28, sample_rate_hz=10230000))
    yield 'legacy', dict(version=1, int16=False, receiver=dict(signal='GPS-L2C', sample_rate_hz=10230000,
                         auto_discover_colocated_nav=False, duration_ms=0, prn=0, acquisition_threshold=-1))


def check(binary, root, rune):
    def call(*argv, fail=False):
        r = subprocess.run([binary, *map(str, argv)], env=dict(os.environ, BLOOD_THREADS='2'),
                           capture_output=True, timeout=90)
        require(r.returncode == (2 if fail else 0), (argv, r.returncode, r.stderr[:350]))
        return r.stdout

    path = root/'测试缺失文件.iq'

    def read(p, fail=False):
        out = call('--preset', '--load-preset', p, path, fail=fail)
        if not fail:
            c = json.loads(out)
            require(c['file'] == str(path), 'wrong input binding')
            return c

    def write(name, raw):
        f = root / (name + '.json')
        with f.open('xb') as fp:
            fp.write(raw if isinstance(raw, bytes) else json.dumps(raw).encode())
        return f

    inputs = {name: write('in-'+name, p) for name, p in examples()}
    app = None
    if rune:
        ui = import_module('check-l5-workbench')
        app = ui.Desktop(root/'rune', rune, {})
        steps = ['new-analysis']
        for band in ('l1ca', 'l2c', 'l5', 'l1c', 'b1i'):
            inputs[band] = root / (band + '.json')
            steps.extend(['signal-'+band, 'save-settings', ui.dialog(inputs[band])])
        app.run('original', steps, size=(1568, 900))
    returns = {}
    for name, p in inputs.items():
        c = read(p)
        if name == '1':
            require(c['prns'] == [1] and c['duration_ms'] == 40 and c['step_hz'] == 500 and c['discover_nav'], c)
        if name == '12':
            require(c['prns'] == [1, 3] and c['cold_ms'] == c['retry_ms'] == 399 and c['cn0_window'] == 100
                    and c['min_lock'] == c['tracking_cn0'] == 0 and c['spacing'] == .1 and not c['profile'], c)
        if name == '17':
            require(c['prns'] == [1, 63] and c['cn0_window'] == 33 and c['min_lock'] == .45 and c['tracking_cn0'] == 8, c)
        if name == '18':
            require(c['reference_week'] == 0 and c['resolve_ms'], c)
        if name == '19':
            require(c['recording_date'] == '2026-07-01' and c['approximate'] == [41.2, 1.91, 62.5], c)
        if name == 'legacy':
            require(c['interval_ms'] == 200 and c['step_hz'] == 25 and c['threshold'] == 15, c)
        if name.startswith('cm'):
            require(c['preview'] and c['prns'] == [28] and c['interval_ms'] == 20 and not c['duration_ms'], c)
        if name in ('5', '7', '9', '11', '14', '16'):
            require(c['policy'] == ('L1Reference' if name in ('7', '11', '16') else 'Research'), c)
        for fmt in ['rune-', '']:
            new = root / (fmt + 'out-' + name + '.json')
            args = ['--save-'+fmt+'preset', new, '--load-preset', p, path]
            call(*args)
            raw = new.read_bytes()
            require(str(root).encode() not in raw and read(new) == c, ('roundtrip', name, fmt))
            call(*args, fail=True)
            require(new.read_bytes() == raw, 'replaced an existing preset')
            if fmt:
                returns[name] = new
                if name.isdigit():
                    require(json.loads(raw)['version'] == (17 if name == '12' else int(name)), name)
    invalid = [b'{', b'\x80', b' ' * 1048577, b'{"version":1,"int16":false,"int16":true,"receiver":{}}']
    for name, p in examples():
        bad = deepcopy(p)
        bad['version'] = 20
        invalid.append(bad)
        if name in ('5', '7', '9', '11', '14', '16'):
            p['receiver'].pop('l5_health_policy')
            invalid.append(p)
    cases = dict(examples())
    for v, patch in [(1, {'unknown': 0}), (1, {'prn': '1'}), (1, {'duration_ms': 0}), (1, {'min_cn0': 81}),
                     (1, {'recording_time': 'Conflict'}), (3, {'cold_interval_ms': 111}), (3, {'prn': 8}),
                     (7, {'cnav_quality': {}}), (12, {'parallel_tracking': False}), (12, {'component_prns': 1}),
                     (17, {'component_prns': 1 << 63 | 2}), (17, {'prn': 2}), (17, {'component_tuning': None}),
                     (18, {'gps_week_rollover_reference': 65536}), (19, {'recording_time': {'Utc': '2026-09-07T00:00:00'}}),
                     (19, {'recording_time': {'Date': '2026-02-29'}}), (19, {'gps_week_rollover_reference': 0}),
                     (13, {'cnav_admission': None}), (15, {'profile_grid': 'wide_fine'}), (16, {'cnav_tuning': None})]:
        bad = deepcopy(cases[str(v)])
        bad['receiver'].update(patch)
        invalid.append(bad)
    for n, item in enumerate(invalid):
        read(write(f'bad-{n}', item), fail=True)
    if app:
        steps = ['new-analysis']
        for name, p in returns.items():
            steps.extend(['load-settings', ui.dialog(p), 'save-settings', ui.dialog(root/('again-'+name+'.json'))])
        app.run('roundtrip', steps, size=(1568, 900))
        for name, p in returns.items():
            require(read(p) == read(root / ('again-'+name+'.json')), ('Rune changed a setting', name))

    options = fixture(root)
    p = root/'portable.json'
    call('--save-preset', p, *options)
    call('--save-rune-preset', root/'subset.json', *options, fail=True)
    require(not (root/'subset.json').exists(), 'unrepresentable subset published')
    expected = call('--jsonl', *options)
    require(call('--jsonl', '--load-preset', p, options[1]) == expected, 'restored receiver output')
    require(call('--scan', '--load-preset', p, options[1]) == call('--scan', *options), 'restored search')
    db = root/'preset.sqlite3'
    run = json.loads(call('--run', db, '--load-preset', p, options[1]))
    require(run['phase'] == 'Complete' and call('--replay', db, run['id']) == expected, 'preset queue')
    print(json.dumps(dict(versions=19, roundtrips=len(inputs), rejected=len(invalid), rune=bool(rune))))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--rune', type=Path, help='Optional original Rune desktop executable')
    args = parser.parse_args()
    parent = ROOT/'target/qa'
    parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-presets-') as work:
        check(args.binary.resolve(), Path(work), args.rune.resolve() if args.rune else None)
