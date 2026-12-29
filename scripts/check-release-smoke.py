"""Exercise a packaged GNSScope binary with Rune's offscreen native tooling."""

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import time
from contextlib import closing

from qa_common import fresh_directory, legacy_update_controls, resolve_version


# Rune draws every virtual frame through --at, even for a single --snap.
# Leave a frame each for press, release and layout before the next action.
FPS = 4
STEP_FRAMES = 3
CAPTURE_TIMEOUT = 180  # Wall seconds, including software GPU startup and run loading.


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def tap(key):
    return dict(type='tap', key=key)


def shortcut(name):
    # Rune uses cmd for the platform's command modifier, including Ctrl on Linux/Windows.
    return dict(type='key', name=name, cmd=True, ctrl=sys.platform != 'darwin')


def visible(item, size):
    x, y, w, h = item['rect']
    return (w > 0 and h > 0 and item['opacity'] > 0.99 and x >= 0 and y >= 0
            and x + w <= size[0] + 1 and y + h <= size[1] + 1)


def check_windows_stack(binary):
    # PE32+ stores SizeOfStackReserve and SizeOfStackCommit 72 bytes into the
    # optional header, following the PE signature and 20-byte COFF header.
    with binary.open('rb') as exe:
        dos = exe.read(64)
        require(len(dos) == 64 and dos[:2] == b'MZ', 'Missing DOS header')
        exe.seek(struct.unpack_from('<I', dos, 60)[0])
        pe = exe.read(112)
    require(len(pe) == 112 and pe[:4] == b'PE\0\0' and pe[24:26] == b'\x0b\x02', 'Expected PE32+')
    reserve, commit = struct.unpack_from('<QQ', pe, 24 + 72)
    print(f'Windows stack reserve {reserve} bytes, initial commit {commit} bytes', flush=True)
    require(reserve >= 8 << 20, 'Expected at least 8 MiB of stack reserve for Rune')


def smoke(binary, output, upgrade_stage=None, expected_version=None):
    workspace = output / '验收 space'
    resuming = upgrade_stage == 'verify'
    workspace.mkdir(exist_ok=resuming)
    library = workspace / '观测 library.sqlite3'
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(library), GNSSCOPE_SPLASH='0', RUNE_GPU_LOG='1')
    env.pop('GNSSCOPE_UPDATE_FAILED', None)
    if sys.platform.startswith('linux'):
        runtime = output / 'xdg-runtime'
        runtime.mkdir(mode=0o700, exist_ok=resuming)
        env['XDG_RUNTIME_DIR'] = str(runtime)
        env.pop('DISPLAY', None)
        env.pop('WAYLAND_DISPLAY', None)

    def capture(name, scale, *steps, settings=False):
        size = (640, 640) if settings else (1568, 900)
        script, tree, png = (workspace / f'{name}.{suffix}' for suffix in ('json', 'tree.json', 'png'))
        events = [dict(step, t=(1 + i * STEP_FRAMES) / FPS) for i, step in enumerate(steps)]
        script.write_text(json.dumps(events), encoding='utf-8')
        at = 1 + len(steps) * STEP_FRAMES / FPS
        command = [str(binary), '--size', f'{size[0]}x{size[1]}', '--scale', str(scale),
                   '--fps', str(FPS), '--at', str(at), '--settle', '--script', str(script),
                   '--tree', str(tree), '--snap', str(png)]
        if settings:
            command.extend(['--window', 'settings'])
        if sys.platform == 'darwin':
            command.append('--chrome')
        log = workspace / f'{name}.log'
        started = time.monotonic()
        try:
            with log.open('xb') as stream:
                result = subprocess.run(command, env=env, cwd=workspace, stdout=stream,
                                        stderr=subprocess.STDOUT, timeout=CAPTURE_TIMEOUT)
        except subprocess.TimeoutExpired as error:
            diagnostics = log.read_text(encoding='utf-8', errors='replace')
            raise RuntimeError(f'{name} timed out after {CAPTURE_TIMEOUT}s\n{diagnostics}') from error
        diagnostics = log.read_text(encoding='utf-8', errors='replace')
        require(result.returncode == 0, f'{name} exited {result.returncode}\n{diagnostics}')
        if sys.platform == 'darwin':
            require(', 0 overlapping elements' in diagnostics, f'{name}: macOS traffic lights\n{diagnostics}')
        data = json.loads(tree.read_text(encoding='utf-8'))
        require(data['viewport'] == list(size) and data['scale'] == scale and not data['warnings'],
                f'{name}: unexpected viewport, scale or tree warnings')
        with png.open('rb') as image:
            header = image.read(24)
        require(header[:16] == b'\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR'
                and struct.unpack('>II', header[16:24]) == tuple(round(n * scale) for n in size)
                and png.stat().st_size > 4096, f'{name}: missing or invalid scaled render')
        frame = {item['key']: item for item in data['elements'] if item.get('key')}
        root = 'settings-window' if settings else 'workbench'
        require(frame[root]['rect'] == [0, 0, *size], f'{name}: invalid window root')
        if name == 'dark-startup':
            for line in diagnostics.splitlines():
                if line.startswith('rune: GPU '):
                    print(line)
        print(f'{name}: {size[0]}x{size[1]} at {scale}x in {time.monotonic() - started:.2f}s', flush=True)
        return frame

    def rows(query):
        require(library.is_file(), 'GNSScope did not create the isolated library')
        wal = library.with_name(library.name + '-wal')
        mode = '?mode=ro' if wal.exists() and wal.stat().st_size else '?mode=ro&immutable=1'
        with closing(sqlite3.connect(library.as_uri() + mode, uri=True)) as db:
            return db.execute(query).fetchall()

    ready = dict(type='mark', name='run-ready', key='timeline-annotations', wait_s=25)
    runs_query = 'SELECT id, source, outcome, settings, snapshot FROM analysis_runs'
    if upgrade_stage:
        # The two invocations straddle an actual installer run on the same path.
        evidence = workspace / 'pre-upgrade.json'
        if not resuming:
            capture('prepare-demo', 1, tap('configuration-tab'), tap('demo-observations'), ready,
                    tap('view-tracking'), tap('tracking-prn-g16'), dict(type='key', name='Right'))
            general = capture('prepare-settings', 1, tap('language-zh'), settings=True)
            appearance = [tap('settings-appearance')] if 'settings-appearance' in general else []
            capture('prepare-theme', 1, *appearance, tap('scheme-light'), settings=True)
        expected = json.loads(evidence.read_bytes()) if resuming else None
        for name in (('upgraded', 'upgraded-restart') if resuming else ('previous',)):
            view = capture(name, 1, ready)
            archived = rows(runs_query)
            require(len(archived) == 1 and archived[0][2] == 'Complete'
                    and json.loads(archived[0][1]) == 'Demo' and json.loads(archived[0][4])['epochs'],
                    f'{name}: missing completed demo')
            require(view['workbench']['fill'] == '#f2f2f4ff' and view['run-status']['text'].startswith('回放'),
                    f'{name}: language, theme or replay was lost')
            state = dict(run=hashlib.sha256(json.dumps(archived).encode()).hexdigest(),
                         cursor=view['cursor-time']['text'], prn=view['inspector-prn']['text'])
            require(state['cursor'] == 'T + 4.100 s' and state['prn'] == 'G16' and 'tracking-history' in view,
                    f'{name}: the saved tracking view was lost')
            if resuming:
                require(state == expected, f'{name}: changes in the saved run or workspace')
            else:
                evidence.write_text(json.dumps(state), encoding='utf-8')
        if not resuming:
            return
        about = capture('upgraded-about', 1, tap('settings-about'), settings=True)
        check_about(about, expected_version)
        print(f"Upgrade and restart passed on {about['about-version']['text']}", flush=True)
        return

    version, _ = resolve_version(expected_version)
    current = tuple(map(int, version.split('-', 1)[0].split('+', 1)[0].split('.'))) >= (0, 8, 9)
    if current and sys.platform == 'win32':
        check_windows_stack(binary)
    boot = capture('dark-startup', 1.25)
    require(boot['workbench']['fill'] == '#111214ff' and boot['open-settings']['label'] == 'Settings…'
            and boot['cursor-time']['text'] == 'T + 4.000 s', 'Unexpected dark startup state')

    iq = workspace / '信号 samples.iq'
    iq.write_bytes(bytes(8192))
    dropped = capture('unicode-file-drop', 1.25, dict(drop_files={'paths': [str(iq)], 'at': [780, 360]}))
    require(dropped['draft-source']['text'] == iq.name and 'timeline' not in dropped,
            'Rune drop_files did not open a draft for the Unicode recording')

    # The compact selector arrived in 0.8.9. A wrapped second option emits no
    # layout warning. Keep this check mandatory even if a draft control is missing.
    if current:
        require('clear-draft' in dropped, 'Missing Clear draft after opening a recording')
        iq.with_suffix('.ini').write_text('#LABSAT3W\nCHN=1\nQUA=3\nSMP=10230000\nCFA=1575420000\n', encoding='ascii')
        l1 = capture('l1-signal-row', 1.5, dict(drop_files={'paths': [str(iq)], 'at': [780, 360]}),
                     dict(type='mark', name='ini-ready', key='format-int8-selection', wait_s=25))
        require('signal-l1ca' in l1 and 'signal-l1c' in l1 and not {'signal-l2c', 'signal-l5', 'signal-b1i'} & l1.keys(),
                'Expected only L1 C/A and L1C for the paired recording')
        x, y, w, _ = l1['signal-l1ca']['rect']
        right, top, _, _ = l1['signal-l1c']['rect']
        require(abs(y - top) < 1 and x + w <= right, 'L1 C/A and L1C must share a row at 150% scale')

    # This control only mounts for a completed run with observations. Rune's keyed
    # wait pumps worker updates with the virtual clock stopped, without GPU draws.
    capture('archive-demo', 1.25, tap('configuration-tab'), tap('demo-observations'), ready)
    archived = rows(runs_query)
    require(len(archived) == 1 and json.loads(archived[0][1]) == 'Demo'
            and archived[0][2] == 'Complete' and bool(json.loads(archived[0][4])['epochs']),
            'The demo did not produce a complete archived snapshot')

    # A direct tap can succeed even when Rune excludes Settings from keyed waits.
    language = tap('language-zh')
    if current:
        language['wait_s'] = 10
    light = capture('chinese-light-settings', 1.5, language, tap('settings-appearance'), tap('scheme-light'), settings=True)
    require(light['settings-window']['fill'] == '#f2f2f4ff' and light['settings-title']['text'] == '设置'
            and visible(light['settings-title'], (640, 640)), 'Chinese light settings did not render')

    about = capture('chinese-about', 1.5, tap('settings-about'), settings=True)
    check_about(about, expected_version)
    updates = capture('chinese-updates', 1.5, tap('settings-about'), tap('about-updates'), settings=True)
    legacy = legacy_update_controls(version)
    require(updates['update-check']['label'] == '检查更新' and all(visible(updates[k], (640,640))
            for k in ('pref-auto-update', 'route-github', 'route-gh-proxy', 'update-check'))
            and ('pref-auto-install' in updates) == legacy and 'update-manual' not in updates,
            'Missing update controls')
    ui = json.loads(rows("SELECT value FROM workbench_preferences WHERE name='interface'")[0][0])
    require(not ui['auto_update'] and ui['update_route'] == 'GitHub'
            and ('auto_install' in ui) == legacy and not ui.get('auto_install'),
            'Unexpected launch, installation or proxy preferences')

    env['GNSSCOPE_UPDATE_FAILED'] = '1'
    recovered = capture('update-recovery', 1.5, settings=True)
    require('安装失败' in recovered['update-status']['text'] and
            all(visible(recovered[k], (640, 640)) for k in ('update-manual', 'update-check')),
            'Missing recovery options after an installer error')
    del env['GNSSCOPE_UPDATE_FAILED']

    note = '发布验收 G16'
    annotations = (shortcut('k'), dict(type='type', text='Annotations', every=0.035),
                   dict(type='key', name='Enter'))
    recorded = capture('chinese-annotation', 1.5, ready, tap('view-tracking'), tap('tracking-prn-g16'),
                       dict(type='key', name='Right'), *annotations, tap('research-add'),
                       dict(type='type', text=note, every=0.04), tap('research-save'))
    require(recorded['workbench']['fill'] == light['settings-window']['fill']
            and recorded['open-settings']['label'] == '设置…'
            and recorded['view-tracking']['label'] == '跟踪'
            and recorded['cursor-time']['text'] == 'T + 4.100 s'
            and 'research-status' not in recorded, 'Localization, keyboard seek or annotation save failed')
    rate = json.loads(archived[0][3])['sample_rate_hz'] // 1000
    expected_epoch = next((index, epoch['start_sample'])
                          for index, epoch in enumerate(json.loads(archived[0][4])['epochs'])
                          if epoch['start_sample'] // rate == 4100)
    note_query = 'SELECT id, run_id, epoch, sample, prn, text FROM run_annotations'
    notes = rows(note_query)
    require(len(notes) == 1 and notes[0][1:] == (archived[0][0], *expected_epoch, 16, note),
            'Saved annotation has the wrong run, epoch, sample, satellite or text')
    note_key = f'annotation-jump-{notes[0][0]}'
    require(recorded[note_key]['label'] == note and visible(recorded[note_key], (1568, 900)),
            'Saved annotation is not visible')

    restarted = capture('restart', 2, ready)
    require(restarted['workbench']['fill'] == light['settings-window']['fill']
            and restarted['run-status']['text'].startswith('回放')
            and restarted['cursor-time']['text'] == 'T + 4.100 s'
            and restarted['inspector-prn']['text'] == 'G16'
            and 'tracking-history' in restarted, 'Restart did not restore the run, view, cursor and language')
    reopened = capture('reopen-annotation', 2, ready, *annotations)
    require(reopened[note_key]['label'] == note and visible(reopened[note_key], (1568, 900)),
            'Annotation is missing after restart')

    exported = workspace / '卫星 observations.csv'
    capture('unicode-csv-export', 2, ready, *annotations, tap(note_key), shortcut('e'),
            dict(type='file-dialog', path=str(exported)))
    with exported.open(encoding='utf-8', newline='') as stream:
        reader = csv.DictReader(stream)
        require({'source', 'elapsed_ms', 'sample_index', 'prn', 'channel', 'events'} <= set(reader.fieldnames or []),
                'CSV observation headers are missing')
        records = list(reader)
    require(bool(records) and {r['source'] for r in records} == {'simulated'}
            and any(r['elapsed_ms'] == '4100' and r['prn'] == 'G16'
                    and int(r['sample_index']) == expected_epoch[1] and r['channel'] == 'Locked' for r in records),
            'CSV is missing the archived G16 observation')
    require(rows(runs_query) == archived,
            'Archived run changed during smoke test')
    require(rows(note_query) == notes, 'The saved annotation changed after restart')


def check_about(about, expected_version=None):
    version, _ = resolve_version(expected_version)
    system = {'darwin': 'macOS', 'win32': 'Windows', 'linux': 'Linux'}[sys.platform]
    require(about['about-version']['text'].startswith(f'v{version}  ·  {system} / ')
            and about['settings-heading']['label'] == '关于 GNSScope'
            and about['about-name']['text'] == 'GNSScope'
            and about['about-author-name']['text'] == 'Wenhao Li'
            and about['about-handle']['text'] == '@Sereinme'
            and about['about-author']['help'] == 'https://github.com/Sereinme'
            and about['about-repository']['help'] == 'https://github.com/Sereinme/GNSScope'
            and all(visible(about[k], (640, 640)) for k in ('about-sky', 'about-icon', 'about-version', 'about-copy',
                    'about-author-icon', 'about-repository-icon',
                    'about-author', 'about-repository', 'about-repository-name',
                    'about-notes', 'settings-updates', 'about-updates', 'settings-general')),
            'Wrong build, missing author or unavailable About controls')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--expect-version', help='Expected version in About, defaults to the desktop manifest')
    parser.add_argument('--output-dir', type=Path, required=True, help='A fresh directory, reused only for verification')
    parser.add_argument('--upgrade-stage', choices=('prepare', 'verify'),
                        help='Prepare with the old installed app, then verify in the same directory after upgrading')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    require(binary.is_file(), f'Not an executable file: {binary}')
    resolve_version(args.expect_version)
    if args.upgrade_stage == 'verify':
        require(not args.output_dir.is_symlink(), 'Refusing symlinked upgrade directory')
        output = args.output_dir.resolve(strict=True)
        require((output / '验收 space' / 'pre-upgrade.json').is_file(), 'Missing prepared upgrade fixture')
    else:
        output = fresh_directory(args.output_dir)
    smoke(binary, output, args.upgrade_stage, args.expect_version)
    print(f'GNSScope release smoke passed. Artifacts: {output}', flush=True)


if __name__ == '__main__':
    main()
