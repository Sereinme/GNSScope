"""Exercise CNAV settings, converted inputs, independent clocks and replay."""
import argparse
from importlib import import_module
import json
from pathlib import Path
import struct
import traceback

from qa_common import digest, fresh_directory, require

ui = import_module('check-l5-workbench')


def edit(field, value):
    return ['config-' + field, dict(type='key', name='a', cmd=True), dict(type='type', text=str(value))]


def real_if(iq, output, rate, negative):
    # Repeat each complex input twice, translate it by ±fs/4, then keep I.
    # The low byte is zero, so the complete file is signed Int16 LE.
    remaining = rate // 1000 * 3220 + 1
    negate = bytes((-i) % 256 if i != 128 else 127 for i in range(256))
    with iq.open('rb') as src, output.open('xb') as dst:
        while remaining:
            n = min(1 << 20, remaining)
            raw = src.read(n + (-n % 4))
            require(len(raw) >= n, 'Short source recording')
            samples = bytearray(len(raw) * 2)
            for phase in range(4):
                part = raw[phase::4]
                if phase in ((2, 3) if negative else (1, 2)):
                    part = part.translate(negate)
                samples[2 * phase + 1::8] = part
            dst.write(samples[:2*n])
            remaining -= n


def check_seals(app, record, rate, samples):
    snapshot = json.loads(record['snapshot'])['l2c']
    directory = app.db.with_name(app.db.name + '.l5-' + str(snapshot['archive_id']))
    for stream in [directory, directory/'epochs']:
        seal = (stream/'complete').read_bytes()
        magic, span, end, size, nonce, step, fs, crc = struct.unpack('<8s7Q', seal)
        require((magic, span, end, size, step, fs, crc) ==
                (b'GNSL5V03', rate*3, samples, (stream/'records').stat().st_size,
                 rate//1000*140, rate, ui.crc64(seal[:56])), 'Incorrect V03 clock or checksum')
        index = (stream/'offsets').read_bytes()
        require(len(index) == 96, 'Expected two three-second segments')
        for i, bounds in enumerate([(step, 21*step), (22*step, samples)]):
            entry = index[48*i:48*(i+1)]
            _, _, first, last, _, checksum = struct.unpack('<6Q', entry)
            require(bounds == (first, last) and ui.crc64(struct.pack('<3Q', nonce, span, i)+entry[:40]) == checksum,
                    'V03 publication assigned to the wrong segment')


def compare_tail(app, rows, rate):
    enter = [ui.wait('current-run-2'), 'experiments-toggle', ui.wait('experiments-search')]
    ready = ui.wait('experiments-prn-28')
    actions = [*enter, 'experiments-run-1', 'experiments-run-2', ready]
    for key, value in [('start', '2.94'), ('end', '3.23')]:
        actions += ['experiments-'+key, dict(type='type', text=value, every=.04)]
    tree = app.run('window', actions+['experiments-apply', ready, 'experiments-prn-28', ready])['final']
    controls = ui.screen(tree)
    x, y, w, h = controls['experiments-scroll']['rect']
    key = 'experiments-plot-1-export'
    out = app.root/'comparison'/'cn0.csv'
    app.run('comparison', [*enter, ready, dict(type='scroll', x=x+w/2, y=y+h/2,
                                               dy=y+h*.32-controls[key]['rect'][1]), key, ui.wait('paper-csv'),
                           'paper-csv', ui.dialog(out), ui.wait('paper-status')])
    exported = ui.read_csv(out)
    expected = [(int(r['sample']), int(r['sample'])/rate, float(r['cn0_dbhz'])) for r in rows[-4:]]
    for rid in ['1', '2']:
        actual = [(int(r['sample']), float(r['elapsed_s']), float(r['y'])) for r in exported
                  if r['run_id'] == rid and r['prn'] == '28' and r['role'] == 'input']
        require(actual == expected, (rid, actual, expected))


def converted(app, band, iq):
    l5 = band == 'l5'
    rate = 61_380_000 if l5 else 20_460_000
    step = rate // 1000 * 140
    samples = 23 * step + 1
    source = app.root/'converted.bin'
    real_if(iq, source, rate, l5)
    app.run('english', ['language-en'], settings=True)
    actions = ui.draft(source, band)[:-2] + ['layout-real', 'format-int16']
    layout = app.run('layout', actions, close=False)['final']
    for key, value in [('sample-rate', rate//1000), ('intermediate-frequency', (-1 if l5 else 1)*rate//4),
                       ('prn', 28), ('doppler-max', 500), ('prns-per-scan', 7)]:
        actions += edit(key, value)
    actions += [ui.reveal_setting(layout, 'config-cn0-samples')]
    for key, value in [('cn0-samples', 7), ('min-cn0', 15), ('coherence', 0.4 if l5 else 0.65),
                       ('loss-periods' if l5 else 'confirmation', 2 if l5 else 5)]:
        actions += edit(key, value)
    actions += ['profile-wide'] + ([] if l5 else ['profile-fine'])
    actions += ['config-carrier-aiding'] + edit('pvt-output-rate-ms', 140)
    actions += ['config-hatch', 'config-kalman', 'config-raim', 'config-average-doppler', ui.shot('edited')]
    for rid, name in enumerate(['parallel', 'serial'], 1):
        if rid == 2:
            actions = ['record-1', ui.wait('replay-view-1'), 'copy-config', ui.reveal_setting(layout, 'config-parallel-acquisition'),
                       'config-parallel-acquisition', 'config-parallel-tracking']
        path = app.root/name/'epochs.csv'
        actions += ['start-analysis', ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'),
                    ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(path)]
        views = app.run(name, actions)
        tree = views['final']
        record = ui.table(app.db)[rid]
        cfg = json.loads(record['settings'])
        require(record['outcome']=='Complete' and record['samples']==samples, (band, record['message']))
        require(cfg['cnav_admission']==dict(min_coherence=0.4 if l5 else 0.65, confirmation=5,
                                            loss_periods=2 if l5 else 1), cfg)
        require(cfg['pvt_output_rate_ms']==140 and cfg['sample_rate_hz']==rate and cfg['prns_per_scan']==7
                and cfg['cn0_samples']==7 and cfg['min_cn0']==15 and cfg['profile_grid']==('wide' if l5 else 'wide_fine')
                and cfg['enable_carrier_smoothing'] and cfg['enable_kalman'] and cfg['average_doppler_over_pvt_epoch']
                and not cfg['carrier_aiding'] and not cfg['enable_raim']
                and cfg['parallel_acquisition']==cfg['parallel_tracking']==(rid==1), cfg)
        if l5:
            check_seals(app, record, rate, samples)
        screen = ui.screen(tree)
        require('cnav-profile-g28' in screen and screen[band+'-timeline']['role']=='slider'
                and 'config-kalman' not in screen and 'snapshot-kalman' in screen, name)
        x, _, width, _ = screen['snapshot-profile']['rect']
        _, top, _, height = screen['snapshot-profile-title']['rect']
        left, bottom, w, _ = screen['snapshot-profile-value']['rect']
        require(bottom >= top + height and left >= x and left+w <= x+width+0.1
                and not screen['snapshot-profile-value'].get('textCut'), 'Clipped profile settings')
        rows = ui.read_csv(path)
        require([int(r['sample']) for r in rows] == [i*step for i in range(1,24)]+[samples], name)
        for row in rows:
            require(None not in row and None not in row.values() and not row['n_sats'] and not row['selected_pvt']
                    and not row['raw_x_m'] and not row['hatch_x_m'], row)
            if l5:
                require(int(row['archive_segment'])==(int(row['sample'])-1)//(3*rate)
                        and float(row['elapsed_s'])==int(row['sample'])/rate, row)
            if not row['prn']:
                require(l5 and row['epoch']=='1' and not row['profile_magnitude'], row)
                continue
            taps = list(map(float, row['profile_magnitude'].split()))
            require(row['prn']=='28' and len(taps)==(13 if l5 else 61) and min(taps)>=0 and max(taps)==1
                    and float(row['profile_step_chips'])==(1/3 if l5 else .05), row)
        if rid == 2:
            require(path.read_bytes()==(app.root/'parallel'/'epochs.csv').read_bytes(), 'Parallel mismatch')

    x, y, w, _ = screen[band+'-timeline']['rect']
    def drag(a, b):
        return [dict(type=t, x=at, y=y+10) for t, at in [('down', a), ('move', b), ('up', b)]]
    source.rename(app.root/'offline.bin')
    offline = app.root/'offline'/'epochs.csv'
    actions = [ui.wait('replay-view-2'), ui.shot('restored')] + drag(x+w/2, x+2) + [ui.shot('first')]
    actions += drag(x+2, x+w-2) + [ui.shot('tail'), 'l2c-prev', ui.shot('prev'), 'l2c-prev', 'l2c-prev',
                                   ui.shot('before'), 'l2c-next', ui.shot('after'), 'l2c-export', ui.dialog(offline)]
    views = app.run('offline', actions)
    for key, index in [('restored',24), ('first',1), ('tail',24), ('prev',23), ('before',21), ('after',22)]:
        labels = ui.labels(views[key])
        precision = 8 if index == 24 else 3
        require(labels['receiver-status']==f'Epoch {index} / 24' and
                labels['cursor-time']==f'{min(index*step,samples)/rate:.{precision}f} s', (key,labels.get('receiver-status')))
    require(offline.read_bytes()==path.read_bytes(), 'Offline export mismatch')
    preset = app.root/'preset'/'options.json'
    app.run('preset', [ui.wait('replay-view-2'), 'copy-config', 'save-settings', ui.dialog(preset),
                       'new-analysis', 'load-settings', ui.dialog(preset)])
    restored = json.loads(preset.read_bytes())
    require(restored==dict(version=13,real=True,int16=True,receiver=cfg), restored)
    compare_tail(app, rows, rate)
    return dict(rate=rate, samples=samples, step=step, epochs=len(rows), taps=len(taps), csv_sha256=digest(path))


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
                actions += [ui.reveal_setting(layout, 'config-code-gain')]
                for field, value in edits.items():
                    if field in loop:
                        actions += edit(field, value)
            actions += [ui.shot('draft'), 'start-analysis']
        actions += [ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'),
                    ui.wait('l2c-diagnostics'), 'l2c-last', 'l2c-export', ui.dialog(csv)]
        views = app.run(name, actions)
        if name == 'base':
            layout = views['draft']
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
        for name, check in [(band, exercise), (band+'-converted', converted)]:
            try:
                report['checks'][name] = check(ui.Desktop(out/name, binary, report), band,
                                               getattr(args, band).resolve(strict=True))
            except Exception:
                report['failures'][name] = traceback.format_exc()
                traceback.print_exc()
    report['passed'] = not report['failures'] and digest(binary) == report['binary_sha256']
    ui.save(out/'summary.json', report)
    return int(not report['passed'])


if __name__ == '__main__':
    raise SystemExit(main())
