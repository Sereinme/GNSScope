#!/usr/bin/env python3
"""macOS overview and replay A/B on isolated copies of the history fixture."""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import statistics
import subprocess
import sys
import threading
from collections import Counter

from qa_common import fresh_directory

history = runpy.run_path(str(Path(__file__).with_name('benchmark-history.py')))
tap, wait, save = (history[k] for k in ('tap', 'wait', 'save'))


def scenario(scene, marker='current-run-'):
    events = [wait(.5, marker + '1'), tap(.65, 'view-overview'), wait(.9, 'overview')]
    if scene == 'static':
        return events, 5
    if scene == 'playback':
        return events + [tap(1., 'first-epoch'), tap(1.4, 'play')], 5
    events += [dict(t=1.2, drop_files=dict(paths=[str(history['IQ'])], at=[760, 380])),
               tap(2., 'start-analysis'), wait(2.3, 'runs-progress'), tap(2.6, 'record-2'),
               wait(3.2, marker + '2'), wait(3.3, 'overview'), tap(3.8, 'first-epoch'),
               tap(4.1, 'play'), wait(5., 'runs-progress')]
    if scene == 'background':
        return events + [wait(8.5, 'runs-progress')], 9
    # Each burst requests three full snapshots. Verify old-view availability
    # during the read and the selected record after the last request resolves.
    for i, at in enumerate([6., 10., 14., 18., 20., 22., 24., 26., 28., 30.]):
        events += burst(at, i, marker)
    events += [wait(32., 'record-6', 90), *burst(32.4, 10, marker)]
    return events, 34


def burst(at, i, marker):
    old, new = (2, 4) if i % 2 == 0 else (4, 2)
    return [dict(tap(at + k * .05, f'record-{rid}'), hold=.018)
            for k, rid in enumerate([3, 1, new])] + [
        dict(t=at+.14, type='mark', name=f'old-{i}', key=f'{marker}{old}', wait_s=.01),
        dict(t=at+.15, type='mark', name=f'visible-{i}', key='overview', wait_s=.01),
        wait(at+.85, f'{marker}{new}'), wait(at+.9, 'overview')]


def presentation(folder, binary, seed):
    """Separate interactive macOS run. Measure the first visible loading frame."""
    folder.mkdir()
    db = folder / 'runs.sqlite3'
    shutil.copyfile(seed, db)
    events, end = scenario('switch')
    # Let the first native draws, GPU pipeline creation and startup replay
    # finish before dispatching the first timed interaction.
    for event in events:
        event['t'] += 2
    # A native host can keep showing the pre-load tree until a real hover
    # changes. Move onto a visible row after each asynchronous read.
    events[:0] = [wait(1., 'record-1')]
    end += 2
    # The window host ignores key waits. Resolve the old view with a real
    # pointer move and validate every completed switch in the desktop log.
    timeline = []
    for event in events:
        if event.get('type') == 'move' and event.get('key', '').startswith('current-run-'):
            timeline.append(dict(t=event['t'] - .2, type='move', key='record-3'))
        event.pop('wait_s', None)
        if event.get('type') == 'mark' and 'key' in event:
            event.pop('name')
            event['type'] = 'move'
        timeline.append(event)
    timeline.append(dict(t=end, type='mark', name='end'))
    save(folder / 'input.json', timeline)
    env = dict(os.environ, GNSSCOPE_SPLASH='0', GNSSCOPE_RUNE_LIBRARY=str(db),
               GNSSCOPE_DESKTOP_TIMING='1', GNSSCOPE_PRESENTATION_TIMING='script')
    cmd = [str(binary), '--window', 'main', '--window-script', str(folder / 'input.json')]
    # Rune leaves the window open when the script ends. Stop only this disposable
    # process, after the final frame. Use the headless run for persistence checks.
    with subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True) as process, (folder / 'run.log').open('x') as log:
        timer = threading.Timer(end + 30, process.kill)
        timer.start()
        try:
            for line in process.stdout:
                log.write(line)
                if line.startswith(('rune-script-done ', 'rune-script-error ')):
                    break
        finally:
            timer.cancel()
            process.terminate()
    log = (folder / 'run.log').read_text()
    if 'rune-script-done ' not in log:
        raise RuntimeError(f'{folder}: {log.splitlines()[-1:] or "No window output"}')
    events = history['replay']['timings'](log)
    check_switches(events)
    assert any(e['stage'] == 'sqlite_commit' and e['result'] == 'Complete' for e in events)
    # The initial selection of run 2 is a warm-up. Its timestamp alone cannot
    # establish that a burst produced visible feedback on either side of commit.
    bursts = log[log.index('stage=replay_request record=3 '):]
    before, marker, after = bursts.partition('stage=sqlite_commit record=6 result=Complete')
    assert marker and 'stage=replay_request record=3 ' in after
    after = after[after.index('stage=replay_request record=3 '):]
    result = dict(all_events=presentation_stats(log), before_commit=presentation_stats(before),
                  after_commit=presentation_stats(after))
    save(folder / 'presentation.json', result)
    for phase in ('before_commit', 'after_commit'):
        stats = result[phase]
        if not stats['milliseconds']:
            raise RuntimeError(f'No presentation timestamps for {phase}. Check the active display and {folder / "run.log"}')
        print(folder.name, phase, stats['statuses'], stats['p95'], stats['maximum'], flush=True)


def presentation_stats(log):
    statuses = Counter(re.findall(r'GNSSCOPE_SCRIPT_PRESENTATION .*?status=(\w+)', log))
    ms = sorted(int(us) / 1000 for us in re.findall(r'handler_to_present_us=(\d+)', log))
    assert len(ms) == statuses['presented'], statuses
    return dict(statuses=statuses, milliseconds=ms, median=statistics.median(ms) if ms else None,
                p95=ms[(95 * len(ms) - 1) // 100] if ms else None, maximum=ms[-1] if ms else None)


def check_switches(events):
    expected = [4, 2] * 5 + [4]
    requests = [e['record'] for e in events if e['stage'] == 'replay_request']
    applied = [e['record'] for e in events if e['stage'] == 'replay_apply']
    assert requests == [1, 2] + [rid for new in expected for rid in (3, 1, new)], requests
    assert applied == [1, 2, *expected], applied


def run(folder, binary, seed, original, scene, profile=False, *, legacy=False):
    folder.mkdir()
    db = folder / 'runs.sqlite3'
    shutil.copyfile(seed, db)
    marker = 'run-tab-active-' if legacy else 'current-run-'
    events, end = scenario(scene, marker)
    save(folder / 'input.json', events)
    env = dict(os.environ, GNSSCOPE_SPLASH='0', GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_DESKTOP_TIMING='1')
    cmd = [str(binary), '--size', '1568x900', '--chrome', '--scale', '1', '--realtime',
           '--at', str(end), '--script', str(folder / 'input.json'), '--tree', str(folder / 'run.tree')]
    with (folder / 'run.log').open('x') as output:
        with subprocess.Popen(cmd, env=env, stdout=output, stderr=output) as process:
            if profile:
                subprocess.run(['/usr/bin/sample', str(process.pid), '8', '2', '-file', str(folder / 'stacks.txt')], check=True)
            if process.wait(timeout=end + 100):
                raise RuntimeError(folder / 'run.log')
    if profile:
        subprocess.run([sys.executable, '-B', str(Path(__file__).with_name('replay-flamegraph.py')),
                        str(folder / 'stacks.txt'), str(folder / 'flame.svg')], check=True)
    log = (folder / 'run.log').read_text()
    assert f'{end * 60 + 1} frames at 60 fps' in log, folder
    p95, peak = map(float, re.search(r'frame cpu .*? p95 ([\d.]+) max ([\d.]+)', log).groups())
    events = history['replay']['timings'](log)
    applied, requests = [], []
    for event in events:
        assert event['result'] not in ('error', 'missing', 'save_error'), (folder, event)
        if event['stage'] == 'replay_request':
            requests.append(event['record'])
        if event['stage'] == 'replay_apply':
            assert requests[-1] == event['record'], (folder, event)
            applied.append(event['record'])
    tree = json.loads((folder / 'run.tree').read_text())
    keys = {e['key']: e for e in tree['elements'] if e.get('key')}
    assert 'overview' in keys and not tree['warnings'], folder
    if scene != 'switch':
        assert keys['play']['label'] == ('Play replay' if scene == 'static' else 'Pause replay'), folder
    if scene == 'switch':
        check_switches(events)
        assert 'record-6' in keys and marker + '4' in keys
        assert any(e['stage'] == 'sqlite_commit' and e['result'] == 'Complete' for e in events)
        assert log.index('rune-mark visible-0 ') < log.index('stage=sqlite_commit') < log.index('rune-mark old-10 ')
        with history['readonly'](db) as conn:
            records = history['records'](conn)
            assert all(records[i] == record for i, record in original.items())
            session, = conn.execute("SELECT value FROM workbench_preferences WHERE name='analysis_workspace'").fetchone()
            assert json.loads(session)['run_id'] == 4
    elif scene == 'background':
        assert applied == [1, 2] and 'runs-progress' in keys
    else:
        assert applied == [1]
    print(folder.name, p95, peak, flush=True)
    save(folder / 'timings.json', events)
    stages = {key: [e['elapsed_us'] / 1000 for e in events if e['stage'] == key and e['result'] != 'cancelled']
              for key in sorted({e['stage'] for e in events})}
    return dict(p95=p95, maximum=peak, cursor=keys['cursor-time']['text'],
                max_ms={k: max(v) for k, v in stages.items() if v})


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--baseline', type=Path, required=True)
    ap.add_argument('--legacy-baseline', action='store_true', help='The baseline identifies runs with tabs (0.8.2 and earlier)')
    ap.add_argument('--candidate', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--scenes', nargs='+', choices=['static', 'playback', 'background', 'switch', 'profile', 'presentation'],
                    default=['static', 'playback', 'background', 'switch', 'profile'])
    args = ap.parse_args()
    if not __debug__ or sys.platform != 'darwin':
        ap.error('Use macOS with Python assertions enabled')
    out = fresh_directory(args.out)
    seed = out / 'seed.sqlite3'
    original = history['fixture'](seed)
    bins = {'baseline': args.baseline.resolve(), 'candidate': args.candidate.resolve()}
    paths = dict(bins, iq=history['IQ'], seed=seed, l1=history['L1'], demo=history['DEMO'])
    manifest = {k: history['digest'](v) for k, v in paths.items()}
    save(out / 'manifest.json', manifest)
    for key in ('iq', 'l1', 'demo'):
        assert manifest[key] == history['EXPECTED'][key], f'Unexpected {key} fixture'
    results = {}
    for scene in args.scenes:
        if scene == 'presentation':
            presentation(out / 'presentation', bins['candidate'], seed)
            continue
        rows = {name: [] for name in bins}
        for i in range(1 if scene in ('switch', 'profile') else 5):
            for name in list(bins)[::1 if i % 2 == 0 else -1]:
                path = out / f'{scene}-{name}-{i}'
                rows[name].append(run(path, bins[name], seed, original, 'background' if scene == 'profile' else scene,
                                      scene == 'profile', legacy=name == 'baseline' and args.legacy_baseline))
        medians = {k: statistics.median(r['p95'] for r in values) for k, values in rows.items()}
        if scene in ('static', 'playback'):
            assert len({r['cursor'] for group in rows.values() for r in group}) == 1, rows
        results[scene] = dict(runs=rows, median=medians, ratio=medians['candidate']/medians['baseline'])
        save(out / f'{scene}.json', results[scene])
    save(out / 'report.json', results)
    assert all(history['digest'](v) == manifest[k] for k, v in paths.items()), 'Benchmark input changed'
    for scene, group in results.items():
        if scene in ('static', 'playback'):
            assert group['ratio'] <= 1.1, (scene, group)
        if scene in ('background', 'switch'):
            assert all(r['p95'] <= 12 and r['maximum'] <= 100 for r in group['runs']['candidate']), group


if __name__ == '__main__':
    main()
