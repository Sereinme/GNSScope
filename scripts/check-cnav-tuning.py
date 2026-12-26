"""Exercise both CNAV receivers with a short, non-integral final epoch on real IQ."""
import argparse
from importlib import import_module
import json
from pathlib import Path
import traceback

from qa_common import digest, fresh_directory, require

ui = import_module('check-l5-workbench')


def edit(field, value):
    return ['config-' + field, dict(type='key', name='a', cmd=True), dict(type='type', text=str(value))]


def exercise(app, band, iq):
    l5 = band == 'l5'
    ms = 30690 if l5 else 10230
    app.run('english', ['language-en'], settings=True)
    base = {'duration': 627, 'prn': 28, 'doppler-max': 500}
    loop = {'code-gain': 0.15, 'carrier-gain': 0.44, 'tap-radius': 2, 'cn0-alpha': 0.5}
    options = {'integration': 16 if l5 else 60, 'doppler-step': 250 if l5 else 10,
               'reacquisition-interval-ms': 2000 if l5 else 640, **loop}
    runs = [('base', {}), *((k, {k: v}) for k, v in loop.items()), ('all', options), ('again', options)]
    results = {}
    for rid, (name, edits) in enumerate(runs, 1):
        csv = app.root / name / 'epochs.csv'
        if name == 'again':
            actions = [f'record-{rid-1}', ui.wait(f'replay-view-{rid-1}'), 'rerun']
        else:
            actions = ui.draft(iq, band)[:-2]
            values = {**base, **edits}
            for field, value in values.items():
                if field not in loop:
                    actions += edit(field, value)
            if edits:
                actions += [dict(type='scroll', x=1670, y=640, dy=-460)]
                for field, value in edits.items():
                    if field in loop:
                        actions += edit(field, value)
            actions += [ui.shot('draft'), 'start-analysis']
        actions += [ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'),
                    ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(csv)]
        views = app.run(name, actions)
        saved = ui.screen(views['final'])
        record = ui.table(app.db)[rid]
        cfg = json.loads(record['settings'])
        require(record['outcome'] == 'Complete' and record['samples'] == 627 * ms, (band, name, record['message']))
        require(cfg['prn'] == 28 and cfg['duration_ms'] == 627 and 'l5_health_policy' not in cfg, cfg)
        for f in {**base, **edits}:
            require('config-' + f not in saved and 'snapshot-' + f in saved, f)
        rows = ui.read_csv(csv)
        require([int(r['sample']) for r in rows] == [t * ms for t in (200, 400, 600, 627)], name)
        require(all(r['prn'] == '28' and r['q5_locked' if l5 else 'cm_locked'] == 'true'
                    and not r['n_sats'] and r['used'] != 'true' for r in rows), name)
        results[name] = {k: rows[-1][k] for k in ('symbol_sample', 'doppler_hz', 'cn0_dbhz')}
        if name == 'all':
            require(cfg['reacquisition_interval_ms'] == options['reacquisition-interval-ms']
                    and cfg['acquisition_window_ms'] == options['integration'] and cfg['cn0_alpha'] == 0.5
                    and cfg['doppler_step_hz'] == options['doppler-step'] and cfg['cnav_tuning'] ==
                    dict(dll_gain=0.15, carrier_gain=0.44, tap_radius_samples=2), cfg)
        if name == 'again':
            require(csv.read_bytes() == (app.root/'all'/'epochs.csv').read_bytes(), 'Rerun CSV changed')
            preset = app.root/'restore'/'settings.json'
            views = app.run('restore', [f'record-{rid}', ui.wait(f'replay-view-{rid}'), 'copy-config',
                                        'save-settings', ui.dialog(preset), 'new-analysis', 'load-settings', ui.dialog(preset)])
            data = json.loads(preset.read_bytes())
            require(data['version'] == 8 and data['receiver'] == cfg, data)
            for f, value in {**base, **options}.items():
                require(ui.labels(views['final'])['config-' + f] == str(value), f)
    for field, metric in [('code-gain', 'symbol_sample'), ('tap-radius', 'symbol_sample'),
                          ('carrier-gain', 'doppler_hz'), ('cn0-alpha', 'cn0_dbhz')]:
        require(results[field][metric] != results['base'][metric], (band, field, results))
    for metric in ['symbol_sample', 'doppler_hz']:
        require(results['cn0-alpha'][metric] == results['base'][metric], (band, metric))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ['binary', 'l2c', 'l5', 'out']:
        parser.add_argument('--' + key, type=Path, required=True)
    args = parser.parse_args()
    out = fresh_directory(args.out)
    binary = args.binary.resolve(strict=True)
    report = dict(binary_sha256=digest(binary), checks={}, failures={})
    for band in ['l2c', 'l5']:
        try:
            report['checks'][band] = exercise(ui.Desktop(out/band, binary, report), band,
                                              getattr(args, band).resolve(strict=True))
        except Exception:
            report['failures'][band] = traceback.format_exc()
            traceback.print_exc()
    report['passed'] = not report['failures'] and digest(binary) == report['binary_sha256']
    ui.save(out/'summary.json', report)
    return int(not report['passed'])


if __name__ == '__main__':
    raise SystemExit(main())
