"""Exercise GPS-L2C record 3 in a supplied Rune build, using disposable library copies.

python3 -B scripts/check-l2c-interaction.py --binary PATH --library PATH \
    --out target/qa/interaction-01
"""

import argparse
import json
import os
import runpy
import shutil
import sys
import time
import traceback
from itertools import product
from pathlib import Path

from qa_common import choice_surface, new_output

HERE = Path(__file__).resolve()
pvt = runpy.run_path(str(HERE.with_name('check-l2c-pvt.py')))
ui = runpy.run_path(str(HERE.with_name('check-replay-interaction.py')))
QA, RATE, require, digest, save, hashes = (pvt[k] for k in ('QA', 'RATE', 'require', 'digest', 'save', 'record_hashes'))
tap, wait, capture, elements = (ui[k] for k in ('tap', 'wait', 'capture', 'elements'))
records = pvt['old']['records']
IQ = pvt['old']['IQ']
WIDE, SMALL = ui['WIDE'], ui['SMALL']
COLORS = {'light': '#f2f2f4ff', 'dark': '#111214ff'}
STATUS = {'tracking': ('Tracking', '跟踪中'), 'cnav': ('Decoding CNAV', '解码 CNAV'), 'fix': ('Position fix', '已定位')}


def copy_library(source, folder, expected):
    folder.mkdir()
    db = folder / 'runs.sqlite3'
    shutil.copyfile(source, db)
    require(digest(db) == expected, 'Library changed during copy')
    return db


def inside(rect, viewport):
    x, y, w, h = rect
    left, top, width, height = viewport
    return (w > 0 and h > 0 and x >= left-.1 and y >= top-.1 and
            x+w <= left+width+.1 and y+h <= top+height+.1)


def check_satellites(tree, epoch, zh, small):
    locks = ('未锁定', '锁定') if zh else ('Unlocked', 'Locked')
    flags = ('否', '是') if zh else ('No', 'Yes')
    s = elements(tree)
    require(s['l2c-satellites']['role'] == 'table' and ('l2c-satellite-header' in s) != small,
            'Wrong observation table layout')
    if not small:
        headings = [e for e in tree['elements'] if e.get('text') and 'l2c-satellite-header' in e['path'].split('/')]
        require(len(headings) >= 10 and all(inside(e['rect'], s['l2c-satellite-header']['rect']) for e in headings),
                'Clipped header')
    for c in epoch['channels']:
        def number(k, precision):
            return '—' if c[k] is None else f'{float(c[k]):.{precision}f}'

        prn = f'G{c["prn"]:02}'
        mt = '—' if c['message_type'] is None else c['message_type']
        expected = [prn, locks[c['cm_locked']], locks[c['cl_locked']], f'{c["frames"]} / {mt}',
                    flags[c['ephemeris']], number('pseudorange_m', 3), number('doppler_hz', 2),
                    number('cn0_dbhz', 1), flags[c['used']], number('residual_m', 3)]
        key = 'l2c-' + prn.lower()
        readings = [e for e in tree['elements'] if e.get('text') and key in e['path'].split('/')]
        cells = [e['text'] for e in readings]
        values = cells[1::2] if small else cells
        require(values == expected, f'{prn}: {values!r} expected {expected!r}')
        require(all(inside(e['rect'], s[key]['rect']) for e in readings), f'Clipped observations for {prn}')
        if small:
            require(readings[10]['rect'][1] < readings[14]['rect'][1] == readings[16]['rect'][1],
                    f'{prn} quality fields moved between rows')
        else:
            def right(e):
                return e['rect'][0] + e['rect'][2]
            for i in (3, 5, 6, 7, 9):
                require(abs(right(headings[i]) - right(readings[i])) < 1, f'{prn} column {i} misaligned')


def check_screen(tree, epochs, index, zh, scheme, playing=False):
    s = elements(tree)
    labels = {k: v.get('text') for k, v in s.items()}
    epoch = epochs[index]
    require(s['workbench']['fill'] == COLORS[scheme], f'Wrong theme {scheme}')
    require(labels['run-status'] == ('回放 · 已完成' if zh else 'Replay · Complete'), 'Not completed replay')
    require(labels['l2c-status'] == STATUS[epoch['status']][zh], f'Wrong status {labels["l2c-status"]}')
    require(s['l2c-status']['role'] == 'status' and labels['l2c-duration'] == f"/ {epochs[-1]['sample']/RATE:.3f} s"
            and not {'l2c-pause', 'l2c-cancel', 'follow', 'live-epoch-range'} & s.keys(), 'Wrong replay actions or duration')
    expected = f'{"历元" if zh else "Epoch"} {index+1} / {len(epochs)}'
    require(labels['receiver-status'] == expected, f'{labels["receiver-status"]} expected {expected}')
    help_text = (('Play replay', '开始回放'), ('Pause replay', '暂停回放'))[playing][zh]
    require(s['play']['help'].startswith(help_text), f'Unexpected transport {s["play"]["help"]}')
    viewport = s['l2c-scroll']['rect']
    for key in ('play', 'cursor-time', 'receiver-status', 'l2c-first', 'l2c-prev', 'l2c-next', 'l2c-last',
                'l2c-status', 'l2c-export', 'l2c-position', 'l2c-velocity', 'l2c-time', 'l2c-utc',
                'l2c-clock', 'l2c-dop', 'l2c-quality'):
        require(inside(s[key]['rect'], viewport), f'{key} clipped: {s[key]["rect"]} in {viewport}')
    pvt['check_view'](labels, epoch)
    check_satellites(tree, epoch, zh, tree['viewport'][0] == 540)
    return dict(epoch=index+1, cursor=labels['cursor-time'], status=labels['l2c-status'],
                transport=s['play']['help'], quality=labels['l2c-quality'], fill=s['workbench']['fill'])


def shift(t, direction):
    return dict(t=t, type='key', name=direction, shift=True)


def matrix_case(binary, db, epochs, lang, scheme, size, audit):
    zh, small = lang == 'zh', size == SMALL
    trees, _ = capture(binary, db, 'settings', [tap(.25, 'language-' + lang), tap(.6, 'settings-appearance'),
                                               tap(.95, 'palette-graphite'), tap(1.3, 'scheme-' + scheme)], dict(ready=2.6),
                       size='548x608', settings=True)
    require(elements(trees['ready'])['settings-window']['fill'] == COLORS[scheme], 'Settings theme mismatch')
    end = len(epochs)-1
    cnav, fix = (next(i for i, e in enumerate(epochs) if e['status'] == status) for status in ('cnav', 'fix'))
    # Recording groups push the second record below the compact viewport.
    events = ([tap(.35, 'nav-runs'), dict(t=.55, type='scroll', x=270, y=350, dy=-210)] if small else []) + [
        tap(.9, 'record-3'), wait(1.15, 'l2c-diagnostics'), tap(1.6, 'l2c-first'), tap(2, 'l2c-next'),
        tap(2.4, 'l2c-prev'), tap(2.8, 'l2c-last'), tap(3.2, 'l2c-prev'), tap(3.6, 'l2c-next'),
        shift(4, 'Left'), shift(4.4, 'Left'), tap(4.8, 'l2c-first'), shift(5.2, 'Right'), shift(5.6, 'Right')]
    points = dict(first=(1.9, 0), next=(2.3, 1), prev=(2.7, 0), last=(3.1, end),
                  penultimate=(3.5, end-1), end=(3.9, end), left_fix=(4.3, fix), left_cnav=(4.7, cnav),
                  start=(5.1, 0), right_cnav=(5.5, cnav), right_fix=(6.1, fix))
    trees, log = capture(binary, db, 'navigate', events, {k: t for k, (t, _) in points.items()}, size=size)
    require('stage=replay_load record=3 result=sqlite' in log, 'No SQLite load for record 3')
    for name, (_, index) in points.items():
        audit[name] = check_screen(trees[name], epochs, index, zh, scheme)

    # Restore without selecting a history row or issuing a seek first.
    trees, log = capture(binary, db, 'missing', [wait(.25, 'l2c-diagnostics'), tap(1.15, 'l2c-prev'),
                                               dict(t=1.35, type='move', x=4, y=48)],
                         dict(restored=.9, missing=1.75), size=size)
    require('stage=replay_load record=3 result=sqlite' in log, 'Restart did not restore record 3')
    audit['restored'] = check_screen(trees['restored'], epochs, fix, zh, scheme)
    audit['missing'] = check_screen(trees['missing'], epochs, fix-1, zh, scheme)
    require(audit['missing']['quality'] == '—', 'Stale solution before first fix')

    events = [wait(.25, 'l2c-diagnostics'), tap(1.1, 'l2c-next'), tap(1.6, 'play'), tap(3, 'play'),
              dict(t=3.2, type='move', x=4, y=48), dict(t=4.1, close_request=True)]
    trees, _ = capture(binary, db, 'playback', events,
                       dict(reopened=.85, fixed=1.45, playing=2.6, paused=3.35, held=4.35), size=size)
    audit['reopened'] = check_screen(trees['reopened'], epochs, fix-1, zh, scheme)
    audit['fixed'] = check_screen(trees['fixed'], epochs, fix, zh, scheme)
    for name in ('playing', 'paused', 'held'):
        index = int(elements(trees[name])['receiver-status']['text'].split()[1])-1
        audit[name] = check_screen(trees[name], epochs, index, zh, scheme, name == 'playing')
    require(fix+1 < audit['playing']['epoch'] <= audit['paused']['epoch'] < len(epochs)
            and audit['paused'] == audit['held'], 'Playback did not advance or pause')
    # A plain headless --at exit skips the native close callback that saves playback progress.
    events = [wait(.25, 'l2c-diagnostics')]
    times = dict(resumed=.75)
    if small:
        bottom = 'l2c-g%02d' % epochs[fix]['channels'][-1]['prn']
        events.extend([tap(.95, 'l2c-last'), shift(1.35, 'Left'), dict(t=2, type='scroll', x=270, y=350, dy=-1200)])
        times.update(top=1.75, bottom=2.8)
    trees, log = capture(binary, db, 'restart-paused', events, times, size=size)
    require('stage=replay_load record=3 result=sqlite' in log, 'No SQLite restore after close')
    audit['resumed'] = check_screen(trees['resumed'], epochs, audit['held']['epoch']-1, zh, scheme)
    if small:
        top, scrolled = (elements(trees[k]) for k in ('top', 'bottom'))
        require(scrolled[bottom]['rect'][1] < top[bottom]['rect'][1] and
                inside(scrolled[bottom]['rect'], scrolled['l2c-scroll']['rect']), f'Cannot reach {bottom}')
        require(scrolled['cursor-time']['text'] == audit['fixed']['cursor'], 'Scroll changed cursor')
        audit['scroll'] = dict(last_row=bottom, rect=scrolled[bottom]['rect'])


def cancel_case(binary, db, original, audit):
    record = max(map(int, original)) + 1
    key = f'record-{record}'
    events = [*pvt['choose'](IQ), tap(3, 'start-analysis'), wait(3.2, 'l2c-cancel', 60),
              # The first live snapshot has a pause button but no earlier epoch to seek to.
              wait(3.3, 'live-epoch-range', 60),
              tap(3.7, 'l2c-pause'), tap(4.1, 'l2c-first'), tap(4.8, 'follow'), tap(5.4, 'l2c-pause'),
              tap(6.1, 'l2c-cancel'), wait(6.4, key, 60)]
    # The shared Rune capture helper uses --realtime for the background case.
    trees, log = capture(binary, db, 'background', events, dict(ini=1.85, ready=2.7, started=3.25, live=3.55,
                                paused=4.55, following=5.2, resumed=5.95, done=7.2))
    ini, ready, started, live, paused, following, resumed, done = map(elements, trees.values())
    audit['initial_epochs'] = int(started['receiver-status']['text'].split(' / ')[1])
    require(('live-epoch-range' in started) == (audit['initial_epochs'] > 1), 'Wrong initial seek range')
    audit['live_epochs'] = int(live['receiver-status']['text'].split(' / ')[1])
    require(audit['live_epochs'] >= max(2, audit['initial_epochs']) and live['l2c-first']['focusable'],
            'First epoch unavailable before pause')
    require(paused['l2c-pause']['label'] == paused['runs-pause']['label'] == 'Resume analysis'
            and paused['receiver-status']['text'].startswith('Epoch 1 / ')
            and paused['follow']['help'] == 'Follow latest epoch', 'Pause and seek')
    position, count = following['receiver-status']['text'].split(' / ')
    require(int(count) > 1 and position == 'Epoch ' + count and following['follow']['help'] == 'Stop following latest epoch'
            and following['l2c-progress']['text'] == paused['l2c-progress']['text'], 'Follow moved the paused receiver')
    require(resumed['l2c-pause']['label'] == resumed['runs-pause']['label'] == 'Pause analysis'
            and float(resumed['l2c-progress']['text'].rstrip('%')) > float(paused['l2c-progress']['text'].rstrip('%')),
            'Resume did not advance the receiver')
    audit.update(paused=paused['l2c-progress']['text'], resumed=resumed['l2c-progress']['text'], followed=int(count))
    readout = ini['signal-readout']
    require(ini['draft-source']['text'] == IQ.name and not {'signal-l2cm', 'signal-l2c', 'signal-selector'} & ini.keys()
            and not readout['focusable'] and 'INI' in readout['description']
            and any(e['path'].startswith(readout['path'] + '/') and e.get('text') == 'GPS-L2C'
                    for e in trees['ini']['elements'])
            and choice_surface(ini, 'l2c-positioning')['fill'] != '#00000000'
            and choice_surface(ini, 'l2c-cm-diagnostic')['fill'] == '#00000000' and 'l2c-configuration' in ini
            and any(e.get('text') == 'LabSat 4 INI' for e in trees['ini']['elements']), 'LabSat INI not detected')
    require(ready['l2c-configuration']['label'] == ready['run-signal']['text'] == 'GPS-L2C'
            and not ready['l2c-configuration'].get('text'), 'Failed to select GPS-L2C')
    progress = live['l2c-progress']['text']
    audit.update(record=record, ini=True, selected=ready['run-signal']['text'], live_progress=progress,
                 status=done['run-status']['text'])
    require('l2c-cancel' in live and 'l2c-export' not in live and 0 < float(progress.rstrip('%')) < 100,
            'No active L2C processing before cancellation')
    require(key in done and 'l2c-cancel' not in done and 'l2c-export' not in done
            and audit['status'] in ('Cancelled', '已取消'), 'Run did not stop')
    require(f'stage=sqlite_commit record={record} result=Cancelled' in log, 'Missing cancellation commit')
    saved = hashes(db)
    require(saved.keys() == original.keys() | {str(record)} and all(saved[k] == v for k, v in original.items()),
            'Cancellation changed previous records or added unexpected records')
    rid, outcome, source, samples, _, settings, snapshot = records(db)[-1]
    cfg = json.loads(settings)
    audit.update(outcome=outcome, samples=samples, source=json.loads(source), snapshot_null=snapshot is None,
                 unchanged_records=sorted(map(int, original)), settings=cfg)
    require((rid, outcome, snapshot) == (record, 'Cancelled', None) and 0 < samples < IQ.stat().st_size//2,
            f'Unexpected cancellation: #{rid} {outcome} samples={samples} snapshot_null={snapshot is None}')
    require(audit['source'] == {'File': {'path': str(IQ), 'format': 'Int8'}} and cfg['signal'] == 'GPS-L2C'
            and cfg['sample_rate_hz'] == RATE and cfg['prn'] == 0, 'Wrong cancelled run source or settings')
    trees, _ = capture(binary, db, 'restart', [wait(.25, key), tap(.75, 'record-3'),
                        wait(1, 'l2c-diagnostics'), tap(1.5, 'l2c-last')], dict(restored=2.15))
    screen = elements(trees['restored'])
    require(key in screen and screen['l2c-status']['text'] in STATUS['fix'] and hashes(db) == saved,
            'Restart after cancellation changed records or lost L2C replay')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('binary', 'library', 'out'):
        parser.add_argument('--' + arg, required=True, type=Path)
    args = parser.parse_args()
    binary, source = args.binary.resolve(strict=True), args.library.resolve(strict=True)
    require(sys.platform == 'darwin' and binary.is_file() and os.access(binary, os.X_OK), 'Need macOS Rune executable')
    require(__debug__, 'Run without -O so shared Rune capture assertions remain enabled')
    require(source.is_file(), 'Missing source library')
    pvt['old']['checkpointed'](source)
    out = new_output(args.out, QA)
    report = dict(passed=False, started=time.time(), argv=sys.argv, cases={}, failures={})
    try:
        inputs = [source, IQ, IQ.with_suffix('.ini'), HERE]
        report['binary'] = pvt['identity'](binary)
        report['inputs'] = {str(p): digest(p) for p in inputs}
        source_hash = report['inputs'][str(source)]
        for p in (IQ, IQ.with_suffix('.ini')):
            require(report['inputs'][str(p)] == pvt['old']['FIXTURES'][p], f'Unexpected LabSat fixture {p}')
        seed = copy_library(source, out / 'cancel', source_hash)
        original = report['original'] = hashes(seed)
        require({'1', '2', '3'} <= original.keys(), 'Expected runs 1, 2 and 3')
        row = next(r for r in records(seed) if r[0] == 3)
        require(row[1] == 'Complete' and json.loads(row[-2])['signal'] == 'GPS-L2C', 'Wrong record 3')
        epochs = json.loads(row[-1])['l2c']['epochs']
        first = next(i for i, e in enumerate(epochs) if e['solution'] is not None)
        require(first > 0 and epochs[first]['sample'] == RATE*432//10 and epochs[first-1]['sample'] == RATE*43
                and epochs[first-1]['velocity'] is None and not any(c['used'] for c in epochs[first-1]['channels']),
                'Expected first fix at 43.2 s preceded by missing PVT at 43.0 s')
        report.update(first_fix_epoch=first+1, first_fix_s=epochs[first]['sample']/RATE, epochs=len(epochs))
        for lang, scheme, size in product(('en', 'zh'), ('dark', 'light'), (WIDE, SMALL)):
            name = f'{lang}-{scheme}-{size}'
            audit = report['cases'][name] = {}
            try:
                db = copy_library(source, out / name, source_hash)
                matrix_case(binary, db, epochs, lang, scheme, size, audit)
                require(hashes(db) == original, 'Historical records changed')
                audit['passed'] = True
            except Exception:
                report['failures'][name] = traceback.format_exc()
                print(report['failures'][name], file=sys.stderr)
        report['cancel'] = {}
        cancel_case(binary, seed, original, report['cancel'])
        report['cancel']['passed'] = True
        require(not report['failures'], f'Failed UI cases: {list(report["failures"])}')
        report['passed'] = True
    except Exception:
        report['error'] = traceback.format_exc()
        raise
    finally:
        try:
            if 'inputs' in report:
                report['binary_after'] = pvt['identity'](binary)
                pvt['old']['checkpointed'](source)
                report['source_sha256_after'] = digest(source)
                require(report['binary_after'] == report['binary'] and report['source_sha256_after'] == source_hash,
                        'Executable or source library changed')
                require(all(digest(p) == report['inputs'][str(p)] for p in inputs[1:]), 'Script or LabSat files changed')
        except Exception:
            report.update(passed=False, integrity_error=traceback.format_exc())
            raise
        finally:
            report['finished'] = time.time()
            save(out / 'summary.json', report)
            print(out / 'summary.json', flush=True)


if __name__ == '__main__':
    main()
