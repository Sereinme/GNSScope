"""Rune U1/U2 headless interactions. --baseline runs the synchronous subset only."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import runpy
import select
import shutil
import sqlite3
import subprocess

from qa_common import LABSAT, LABSAT_L1_SHA256, new_output, replay_metadata, require

HERE = Path(__file__).resolve().parent
signal = runpy.run_path(str(HERE / 'check-signal-replay.py'))
workbench = runpy.run_path(str(HERE / 'check-rune-workbench.py'))
save, digest, records = (signal[k] for k in ('save', 'digest', 'records'))
IQ = LABSAT / 'File_L1C(A).dat'
WIDE = '1568x900'
SMALL = '540x520'


def tap(t, key):
    return dict(t=t, type='tap', key=key, wait_s=10)


def wait(t, key, timeout=15):
    # AwaitKey pumps real worker updates with the virtual clock stopped. A mark
    # doesn't move the mouse, change focus or count as an extra user action.
    return dict(t=t, type='mark', name=f'{key}-{t}', key=key, wait_s=timeout)


def key(t, name):
    return dict(t=t, type='key', name=name)


def drop(t):
    return dict(t=t, drop_files=dict(paths=[str(IQ)], at=[760, 380]))


def elements(tree, side=None):
    return {e['key']: e for e in tree['elements'] if e.get('key') and
            (side is None or 'analysis-' + side in e['path'].split('/')[:-1])}


def text(screen, key):
    return screen[key].get('text')


def capture(binary, db, name, events, checkpoints, *, size=WIDE, settings=False, repair=None):
    folder = db.parent / name
    folder.mkdir()
    print(folder, flush=True)
    script = folder / 'input.json'
    save(script, events)
    times = list(checkpoints.values())
    assert times == sorted(set(times)) and times[-1] >= events[-1]['t']
    save(folder / 'times.json', checkpoints)
    cmd = [str(binary), '--size', size, '--scale', '1', '--chrome', '--script', str(script),
           '--at', str(times[-1]), '--tree', 'tree.json', '--snap', 'last.png']
    if len(times) > 1:
        cmd.extend(['--tree-at', ','.join(map(str, times[:-1]))])
    if settings:
        cmd.extend(['--window', 'settings'])
    if name in ('background', 'queue') or repair:
        cmd.append('--realtime')
    home = db.parent / 'home'
    home.mkdir(exist_ok=True)
    env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(folder), PATH='/usr/bin:/bin',
               GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', LC_ALL='C')
    save(folder / 'command.json', dict(argv=cmd, env=env, cwd=str(folder)))
    with (folder / 'run.log').open('x') as f:
        if repair is None:
            subprocess.run(cmd, cwd=folder, env=env, stdout=f, stderr=f, check=True, timeout=510)
        else:
            # Only restore the original bytes after Rune has shown the actual failed load.
            with subprocess.Popen(cmd, cwd=folder, env=env, stdout=subprocess.PIPE, stderr=f, bufsize=0) as proc:
                try:
                    while True:
                        assert select.select([proc.stdout], [], [], 30)[0], 'No failure mark'
                        line = proc.stdout.readline().decode()
                        assert line, 'Rune exited without mounting the retry control'
                        f.write(line)
                        if line.startswith('rune-mark replay-retry-2-'):
                            break
                    with closing(sqlite3.connect(db)) as conn, conn:
                        assert conn.execute('UPDATE analysis_runs SET snapshot=? WHERE id=2', (repair,)).rowcount == 1
                    f.write(proc.communicate(timeout=60)[0].decode())
                    assert proc.returncode == 0, proc.returncode
                finally:
                    if proc.poll() is None:
                        proc.kill()
    log = (folder / 'run.log').read_text()
    assert '0 overlapping elements' in log and (folder / 'last.png').stat().st_size > 10000, name
    trees = {}
    for i, point in enumerate(checkpoints):
        path = folder / ('tree.json' if i == len(times) - 1 else f'tree.{i}.json')
        tree = json.loads(path.read_text())
        assert not tree['warnings'] and tree['viewport'] == list(map(int, size.split('x'))), (point, tree['warnings'])
        trees[point] = tree
    return trees, log


def compare(tree, demo, ms, *, compact=None, zh=False):
    screen = elements(tree)
    if 'runs-progress' in screen:
        assert text(screen, 'run-status').startswith('Processing')
    else:
        assert text(screen, 'run-status') == ('回放 · 已完成' if zh else 'Replay · Complete')
    assert text(screen, 'cursor-time') == f'T + {ms / 1000:.3f} s'
    for k in ('timeline', 'cursor-time'):
        assert sum(e.get('key') == k for e in tree['elements']) == 1
    workbench['check_partitions'](screen, str(ms))
    if compact:
        assert 'analysis-pane-switcher' in screen
    else:
        assert text(screen, 'inspector-run-id') == '#1' and text(screen, 'inspector-prn') == 'G16'
    telemetry = demo['epochs'][ms // 100]['telemetry']
    for side, prn in [('left', 16), ('right', 31)]:
        pane = elements(tree, side)
        if compact and side != compact:
            assert not pane
            continue
        assert text(pane, 'tracking-single-prn-value') == f'G{prn}'
        assert text(pane, 'tracking-single-time-value') == f'{ms / 1000:g} s'
        sat, = [s for s in telemetry['satellites'] if s['prn'] == prn]
        gap = prn == 16 and ms < 6400
        assert (sat['channel'] == 'Healthy') == (not gap)
        expected = ['—'] * 4
        if not gap:
            tr, = [r for r in telemetry['tracks'] if r['prn'] == prn]
            expected = [f"{sat['cn0']:.1f}", f"{sat['doppler']:.0f}", f"{tr['pll_lock']:.3f}", f"{tr['dll_error']:.3f}"]
        if prn == 16:
            if ms in (5200, 6400):
                status = ('确认失锁', '恢复锁定') if zh else ('Confirmed loss', 'Lock restored')
                assert text(pane, 'tracking-single-status') == status[ms == 6400]
            assert text(pane, 'loss-review-message') == 'LOSS G16'
        metrics = ['cn0', 'doppler', 'pll-lock', 'dll-error']
        values = [pane[f'tracking-single-{m}-value'] for m in metrics]
        assert [v['text'] for v in values] == expected, (side, ms, expected)
        for metric, value in zip(metrics, values):
            unit = pane[f'tracking-single-{metric}-unit']['rect']
            x, y, w, _ = value['rect']
            assert x + w <= unit[0] and abs(y - unit[1]) <= 1 and abs(x - values[0]['rect'][0]) <= 1
        workbench['visible_in'](pane, 'tracking-single-cn0-value', 'Tracking')
        if not compact:
            workbench['visible_in'](pane, 'tracking-single-canvas', 'Tracking')
        x, _, w, _ = pane['tracking-single-canvas']['rect']
        cursor = pane['tracking-single-cursor']
        assert cursor['opacity'] > 0 and abs(cursor['rect'][0] - x - 7 - (w - 14) * (ms - 3200) / 5200) <= 1


def focus(tree, expected):
    focused = [e for e in tree['elements'] if e.get('focused') and e.get('focusVisible')]
    assert [e.get('key') for e in focused] == [expected], [e.get('key') for e in focused]
    assert focused[0].get('help')


def concurrent(binary, db, baseline=False):
    capture(binary, db, 'save-demo', [tap(.25, 'demo-observations'), wait(.6, 'record-1')], {'saved': 1.1})
    row, = records(db)
    assert row[:3] == (1, 'Complete', '"Demo"')
    demo = json.loads(row[-1])
    loss = workbench['loss_review_key'](demo, 52, 16).replace('diagnose-loss-', 'event-')
    events = [wait(.1, 'timeline-annotations'), tap(.35, 'new-analysis'), drop(.9), tap(1.6, 'start-analysis'),
              wait(2, 'runs-progress'), tap(2.3, 'record-1'), wait(2.5, 'timeline-annotations'),
              tap(3, 'jump-LOSS'), tap(3.55, 'events'), tap(4.1, loss),
              dict(t=4.7, type='move', key='loss-review-compare', wait_s=10),
              tap(5.6, 'loss-review-compare'), tap(6.2, 'loss-compare-g31'),
              *[tap(7 + .28 * i, 'next-epoch') for i in range(5)], tap(8.8, 'loss-review-recovery'),
              tap(9.4, 'loss-review-event'), key(9.9, 'Tab'), wait(11, 'record-2', 420),
              tap(12, 'loss-review-recovery')]
    trees, log = capture(binary, db, 'background', events, dict(focus=5.4, menu=6, loss=6.8, gap=8.6,
                          restored=9.25, before=10.8, after=11.8, final=12.8))
    assert elements(trees['focus'])['loss-review-event']['focused']
    for point in ('loss', 'before'):
        screen = elements(trees[point])
        assert 'runs-progress' in screen, (point, screen.get('run-status', {}).get('text'), 'Expected active L1 processing')
    progress = [float(text(elements(trees[n]), 'runs-progress').rstrip('%')) for n in ('loss', 'before')]
    assert 0 <= progress[0] < progress[1] < 100, progress
    assert trees['focus']['tooltip']['text'] == 'Compare another satellite'
    workbench['visible_in'](elements(trees['menu']), 'loss-compare-g31', 'loss-compare-options')
    for name, ms in [('loss', 5200), ('gap', 5700), ('restored', 6400), ('before', 5200), ('after', 5200), ('final', 6400)]:
        s = elements(trees[name])
        active = name not in ('after', 'final')
        assert ('runs-progress' in s) == active and ('record-2' in s) != active, name
        compare(trees[name], demo, ms)
    for name in ('before', 'after'):
        focus(trees[name], 'loss-review-compare')
    for side in ('left', 'right'):
        workbench['check_same_rects'](elements(trees['before'], side), elements(trees['after'], side), side,
                                      ('tracking-single-canvas', 'tracking-single-cursor', 'tracking-single-prn-value'))
    old, new = records(db)
    assert old == row and new[:2] == (2, 'Complete') and new[3] == IQ.stat().st_size // 2 == 1121845248
    assert json.loads(new[2]) == {'File': {'path': str(IQ), 'format': 'Int8'}}
    epochs = json.loads(new[-1])['epochs']
    assert json.loads(new[-2])['sample_rate_hz'] == 10230000 and len(epochs) == 1346
    if not baseline:
        # All samples count toward progress. The final 2,988 form no integration.
        last = epochs[-1]
        assert last['samples'] == 10230 and last['start_sample'] + 10230 == new[3] - 2988
        locked = [s for s in last['telemetry']['satellites'] if s['channel'] == 'Healthy']
        assert len(locked) == 9 and all(s['cn0'] and s['doppler'] is not None for s in locked)
    assert 'stage=sqlite_commit record=2 result=Complete' in log and 'stage=ui_final_callback record=2 result=Complete' in log
    save(db.parent / 'background' / 'evidence.json', dict(progress_percent=progress, samples=new[3],
         demo=signal['fingerprint'](old), l1=signal['fingerprint'](new), actions=[loss, 'loss-review-compare', 'loss-compare-g31']))
    return demo


def queue(binary, db):
    events = [drop(.3), tap(1, 'start-analysis'), tap(1.6, 'runs-pause'), tap(2.2, 'new-analysis'),
              tap(2.9, 'reference-iq'), tap(3.6, 'synthetic-iq'), tap(4.4, 'queue-more-1'), tap(4.7, 'queue-up-1'),
              tap(5.2, 'cancel'), wait(5.6, 'record-3', 420)]
    trees, log = capture(binary, db, 'queue', events, dict(paused=2, queued=4.2, moved=5, done=6.5))
    for name in ('paused', 'queued', 'moved'):
        assert elements(trees[name])['runs-pause']['help'] == 'Resume analysis'
        assert text(elements(trees[name]), 'run-status').startswith('Paused')
    assert text(elements(trees['queued']), 'runs-progress') == text(elements(trees['moved']), 'runs-progress')
    def order(name):
        return [elements(trees[name])[f'queue-open-{i}']['label'].split(' · ', 1)[1] for i in range(2)]
    assert order('queued') == order('moved')[::-1] and len(set(order('queued'))) == 2
    assert not {'queue-open-0', 'runs-pause', 'cancel'} & elements(trees['done']).keys()
    first, second, third = records(db)
    assert first[1] == 'Cancelled' and not first[-1] and json.loads(first[2])['File']['path'] == str(IQ)
    assert [(r[1], json.loads(r[2]), r[3]) for r in (second, third)] == [('Complete', 'Zero', 160000), ('Complete', 'Reference', 160000)]
    assert all(f'stage=ui_final_callback record={r[0]} result={r[1]}' in log for r in (first, second, third))


def restart(binary, db, demo):
    original = records(db)
    trees, log = capture(binary, db, 'restart', [wait(.1, 'loss-review-event'), dict(t=1.2, close_request=True)],
                         dict(restored=1, closed=1.5))
    compare(trees['restored'], demo, 6400)
    assert 'stage=replay_load record=1 result=sqlite' in log
    copy = db.parent / 'chinese.sqlite3'
    shutil.copyfile(db, copy)
    capture(binary, copy, 'language', [tap(.25, 'language-zh')], dict(settings=1), settings=True, size='548x608')
    trees, _ = capture(binary, copy, 'chinese', [wait(.1, 'loss-review-event'), tap(.9, 'loss-review-event'),
                       tap(1.6, 'analysis-pane-switcher/activate-right-pane'),
                       tap(2.3, 'analysis-pane-switcher/activate-left-pane'), tap(3, 'loss-review-recovery')],
                       dict(reopen=.7, loss=1.4, peer=2.1, restored=3.7), size=SMALL)
    for name, side, ms in [('reopen', 'left', 6400), ('loss', 'left', 5200), ('peer', 'right', 5200), ('restored', 'left', 6400)]:
        compare(trees[name], demo, ms, compact=side, zh=True)
    assert records(copy) == original == records(db)


def history(binary, db, baseline=False):
    original = records(db)
    copy = db.parent / 'history.sqlite3'
    shutil.copyfile(db, copy)
    events = [wait(.1, 'loss-review-event'), tap(.7, 'record-2'), wait(.95, 'jump-TRIAL-FAILED'),
              tap(1.45, 'last-epoch'), tap(2.2, 'record-1'), wait(2.45, 'jump-LOSS'),
              tap(3, 'new-analysis'), tap(3.8, 'record-2'), wait(4, 'jump-TRIAL-FAILED'),
              tap(4.6, 'last-epoch'), dict(t=5.4, close_request=True)]
    trees, log = capture(binary, copy, 'history', events, dict(l1=2, demo=2.8, draft=3.6, closed=5.7))
    assert log.count('stage=replay_load record=2 result=sqlite') == 2
    assert 'start-analysis' in elements(trees['draft'])
    again, _ = capture(binary, copy, 'restart-l1', [wait(.1, 'jump-TRIAL-FAILED')], dict(reopen=1))
    for tree in (trees['l1'], trees['closed'], again['reopen']):
        s = elements(tree)
        assert text(s, 'inspector-run-id') == '#2'
        assert text(s, 'cursor-time') == ('T + 109.662 s' if baseline else 'T + 109.661 s')
    assert text(elements(trees['demo']), 'inspector-run-id') == '#1'
    assert records(copy) == original
    # Exercise startup fallback with the preferred record damaged only in a disposable copy.
    broken = db.parent / 'fallback.sqlite3'
    shutil.copyfile(copy, broken)
    with closing(sqlite3.connect(broken)) as conn, conn:
        conn.execute("UPDATE analysis_runs SET snapshot='{' WHERE id=2")
    damaged = records(broken)
    trees, log = capture(binary, broken, 'fallback', [wait(.1, 'timeline-annotations')], dict(reopen=1))
    assert 'stage=replay_load record=2 result=error' in log and 'stage=replay_load record=1 result=sqlite' in log
    assert text(elements(trees['reopen']), 'inspector-run-id') == '#1' and records(broken) == damaged


def async_actions(binary, db, demo, report):
    original = records(db)
    for name, action in [('cancel', tap(1.65, 'replay-cancel-2')), ('switch-back', tap(1.65, 'record-1')),
                         ('new-run', tap(1.65, 'new-analysis')), ('close-loading', dict(t=1.65, close_request=True))]:
        copy = db.parent / (name + '.sqlite3')
        shutil.copyfile(db, copy)
        events = [wait(.1, 'loss-review-event'), tap(1, 'record-2'), wait(1.13, 'replay-cancel-2'), action]
        trees, log = capture(binary, copy, name, events, dict(original=.85, loading=1.6, done=3))
        compare(trees['original'], demo, 6400)
        loading, done = elements(trees['loading']), elements(trees['done'])
        workbench['visible_in'](loading, 'replay-cancel-2', 'status-strip')
        assert loading['replay-cancel-2']['help'] == 'Cancel loading replay #2 Space'
        assert text(loading, 'inspector-run-id') == '#1' and text(loading, 'cursor-time') == 'T + 6.400 s'
        assert 'stage=replay_request record=2 result=queued' in log and 'stage=replay_apply record=2' not in log
        if name == 'cancel':
            assert 'stage=replay_load record=2 result=cancelled' in log
        assert not {'replay-cancel-2', 'replay-retry-2'} & done.keys()
        if name == 'new-run':
            assert 'start-analysis' in done and 'loss-review-event' not in done
        else:
            compare(trees['done'], demo, 6400)
        if name == 'close-loading':
            again, _ = capture(binary, copy, 'restart-after-close', [wait(.1, 'loss-review-event')], dict(reopen=1))
            compare(again['reopen'], demo, 6400)
        assert records(copy) == original
        report['passed'].append(name)

    copy = db.parent / 'damaged.sqlite3'
    shutil.copyfile(db, copy)
    with closing(sqlite3.connect(copy)) as conn, conn:
        snapshot, = conn.execute('SELECT snapshot FROM analysis_runs WHERE id=2').fetchone()
        conn.execute('UPDATE analysis_runs SET snapshot=? WHERE id=2', ('{',))
    events = [wait(.1, 'loss-review-event'), tap(.9, 'record-2'), wait(1.3, 'replay-retry-2'),
              tap(3.5, 'replay-retry-2'), wait(3.8, 'jump-TRIAL-FAILED'), tap(4.5, 'last-epoch')]
    trees, log = capture(binary, copy, 'retry', events, dict(original=.7, failed=2.5, retried=5.3), repair=snapshot)
    for point in ('original', 'failed'):
        compare(trees[point], demo, 6400)
    failed, retried = elements(trees['failed']), elements(trees['retried'])
    workbench['visible_in'](failed, 'replay-retry-2', 'status-strip')
    assert failed['replay-retry-2']['help'] == 'Retry loading replay #2 Space'
    assert 'stage=replay_load record=2 result=error' in log and 'stage=replay_load record=2 result=sqlite' in log
    assert text(retried, 'inspector-run-id') == '#2' and text(retried, 'cursor-time') == 'T + 109.661 s'
    assert 'replay-retry-2' not in retried and records(copy) == original
    report['passed'].append('failure-retry')


def delete_sibling(binary, history):
    """Delete a filtered L1 rerun while the original is still selected."""
    db = history.parent / 'delete.sqlite3'
    original = records(history)
    shutil.copyfile(history, db)
    events = [wait(.1, 'jump-TRIAL-FAILED'), tap(.6, 'rerun'), wait(.9, 'record-3', 420),
              dict(t=2, close_request=True)]
    _, log = capture(binary, db, 'second-run', events, dict(saved=2.4))
    assert 'stage=sqlite_commit record=3 result=Complete' in log
    before = records(db)
    assert before[:2] == original and before[2][1:] == original[1][1:]
    with closing(sqlite3.connect(db)) as conn, conn:
        conn.execute("INSERT INTO library_projects VALUES(1,'Shared')")
        conn.execute('INSERT INTO project_recordings VALUES(?,1)', (original[1][2],))
        for rid in (2, 3):
            conn.execute('INSERT INTO run_project_overrides VALUES(?,1)', (rid,))
            conn.execute('INSERT INTO run_details VALUES(?,?,?,1)', (rid, f'Pass {rid}', f'Note {rid}'))
            conn.execute('INSERT INTO run_annotations(run_id,epoch,sample,text) VALUES(?,0,0,?)',
                         (rid, f'Marker {rid}'))

    def check_rows(ids):
        signal['checkpointed'](db)
        with closing(sqlite3.connect(db.as_uri() + '?mode=ro&immutable=1', uri=True)) as conn:
            assert conn.execute('PRAGMA foreign_key_check').fetchall() == []
            assert conn.execute('SELECT * FROM library_projects').fetchall() == [(1, 'Shared')]
            assert conn.execute('SELECT * FROM project_recordings').fetchall() == [(original[1][2], 1)]
            assert conn.execute('SELECT * FROM run_project_overrides ORDER BY run_id').fetchall() == [(i, 1) for i in ids]
            assert conn.execute('SELECT * FROM run_details ORDER BY run_id').fetchall() == [
                (i, f'Pass {i}', f'Note {i}', 1) for i in ids]
            assert conn.execute('SELECT run_id,epoch,sample,text FROM run_annotations ORDER BY run_id').fetchall() == [
                (i, 0, 0, f'Marker {i}') for i in ids]
            prefs, = conn.execute("SELECT value FROM workbench_preferences WHERE name='experiments.v1'").fetchone()
            comparison = json.loads(prefs)
            assert comparison['ids'] == ids[::-1] and comparison['base'] == ids[-1]

    events = [wait(.1, 'current-run-3'), tap(.6, 'record-2'), wait(.9, 'current-run-2'),
              tap(1.4, 'experiments-toggle'), tap(1.9, 'experiments-run-3'), tap(2.4, 'experiments-run-2'),
              wait(2.7, 'experiments-prn-0'), tap(3.4, 'experiments-toggle'), tap(4, 'archive-find'),
              dict(t=4.2, type='type', text='#3', every=.025), tap(4.8, 'run-more-3'), tap(5.2, 'run-delete-3'),
              tap(6, 'run-delete-cancel'), dict(t=7, close_request=True)]
    trees, _ = capture(binary, db, 'delete-cancel', events, dict(compare=3.2, dialog=5.8, cancel=6.7, closed=7.3))
    assert 'experiments-remove-3' in elements(trees['compare'])
    assert elements(trees['dialog'])['run-delete-cancel']['focused']
    cancelled = elements(trees['cancel'])
    assert 'current-run-2' in cancelled and 'record-2' not in cancelled and 'run-starred-3' in cancelled
    assert text(cancelled, 'signal-heading') == 'Pass 2' and 'record-3' in cancelled
    assert text(cancelled, 'inspector-run-id') == '#2' and records(db) == before
    check_rows([2, 3])

    events = [wait(.1, 'current-run-2'), tap(.6, 'archive-find'), dict(t=.9, type='type', text='#3', every=.025),
              tap(1.4, 'run-more-3'), tap(1.9, 'run-delete-3'), tap(2.5, 'run-delete-confirm'),
              dict(t=3.5, close_request=True)]
    trees, log = capture(binary, db, 'delete-confirm', events, dict(removed=3.2, closed=3.9))
    removed = elements(trees['removed'])
    assert text(removed, 'archive-count') == '0 of 2' and 'archive-empty' in removed
    assert 'current-run-2' in removed and 'stage=replay_load record=3' not in log
    assert text(removed, 'inspector-run-id') == '#2' and records(db) == original
    check_rows([2])
    events = [wait(.1, 'jump-TRIAL-FAILED'), tap(1, 'rerun'), wait(1.4, 'record-4', 420)]
    trees, log = capture(binary, db, 'delete-restart', events, dict(reopened=.8, rerun=2.2))
    restored = elements(trees['reopened'])
    assert 'current-run-2' in restored and 'record-3' not in restored and 'run-starred-2' in restored
    assert text(restored, 'inspector-run-id') == '#2' and text(restored, 'cursor-time') == 'T + 109.661 s'
    assert 'stage=sqlite_commit record=4 result=Complete' in log
    assert records(db) == [*original, (4, *original[1][1:])]
    check_rows([2])
    assert records(history) == original


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--baseline', action='store_true', help='Explicitly skip controls absent from round two')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if not __debug__:
        parser.error('Replay QA requires assertions. Disable -O and PYTHONOPTIMIZE.')
    out = new_output(args.out, signal['OUTPUT'])
    report = dict(binary=str(binary), sha256=digest(binary), baseline=args.baseline, passed=[], skipped=[])
    try:
        ini = replay_metadata(IQ)
        report['inputs'] = {str(p): digest(p) for p in (IQ, ini)}
        require(report['inputs'][str(IQ)] == LABSAT_L1_SHA256, 'Expected the full LabSat 4 L1 C/A recording')
        db = out / 'runs.sqlite3'
        demo = concurrent(binary, db, args.baseline)
        report['passed'].append('background')
        queue(binary, out / 'queue.sqlite3')
        report['passed'].append('queue')
        restart(binary, db, demo)
        report['passed'].extend(['restart', 'chinese'])
        history(binary, db, args.baseline)
        report['passed'].extend(['history', 'restart-l1', 'fallback'])
        if args.baseline:
            report['skipped'].extend(['cancel', 'switch-back', 'new-run', 'close-loading', 'failure-retry', 'delete-sibling'])
        else:
            async_actions(binary, db, demo, report)
            delete_sibling(binary, out / 'history.sqlite3')
            report['passed'].append('delete-sibling')
        assert digest(binary) == report['sha256']
        require(all(digest(p) == report['inputs'][str(p)] for p in (IQ, ini)), 'L1 input changed during replay')
    except Exception as exc:
        report['error'] = repr(exc)
        raise
    finally:
        save(out / 'summary.json', report)


if __name__ == '__main__':
    main()
