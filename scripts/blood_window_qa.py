#!/usr/bin/env python3
"""Build a test-only entry point and exercise the actual macOS Blood window."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from blood_qa import ROOT, db_session, require


def launch_check(window, binary, db):
    subprocess.run([window, '--ui', db], check=True, timeout=30)
    require(json.loads(subprocess.check_output([binary, '--jobs', db], timeout=15)) == [], 'preview created a job')
    require(not list(db.parent.glob(db.name + '.run-*')), 'preview wrote an archive')
    with db_session(db) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'preview database')
        prefs = dict(conn.execute('select name,value from preferences'))
        saved = json.loads(prefs['workbench.v1'])
        require(not saved['last'] and not saved['checkpoints'] and 'experiments.v1' not in prefs, 'preview persisted')
    print(f'{db.name} native startup, preview and close passed', flush=True)


def resume_check(window, binary, db, early):
    record = json.loads(subprocess.check_output([binary, '--run', db, '--example', 'demo'], timeout=30))
    archive = Path(f'{db}.run-1')
    frozen = {name: (archive / name).read_bytes() for name in ('index', 'records')}
    subprocess.run([window, '--ui', db], check=True, timeout=30)
    require(json.loads(subprocess.check_output([binary, '--jobs', db])) == [record], 'restart changed run')
    require(all((archive / name).read_bytes() == data for name, data in frozen.items()), 'restart rewrote archive')
    with db_session(db) as conn:
        require(conn.execute('pragma integrity_check').fetchone() == ('ok',), 'resume database')
        saved = json.loads(dict(conn.execute('select name,value from preferences'))['workbench.v1'])
        if early:
            require(not saved['last'] and not saved['checkpoints'], 'saved a placeholder as a real checkpoint')
        else:
            require(saved['last'] == 1 and saved['checkpoints'][0]['location']['epoch'] == 119, 'lost cursor')
    print(f'{db.name} native startup, background replay and close passed', flush=True)


def build(root):
    src = ROOT / 'scripts'
    workspace = shutil.copytree(ROOT / 'blood', root / 'blood')
    desktop = workspace / 'desktop'
    native = desktop / 'native'
    subprocess.run(['clang', '-fobjc-arc', '-Wall', '-Werror', '-framework', 'AppKit', native / 'drop_mac.m',
                    src / 'blood_drop_qa.m', '-o', root / 'drop'], check=True, timeout=45)
    shutil.copyfile(src / 'blood_window_qa.blood', desktop / 'main.blood')
    shutil.copyfile(src / 'blood_window_qa.m', native / 'window_qa.m')
    controller = desktop / 'window.blood'
    code = controller.read_text()
    services = 'needs { ui.WindowHost, ui.desktop.Host, DropHost,'
    require(code.count(services) == 2, 'window service declarations')
    code = code.replace(services, services + ' WindowCheck,')
    for anchor, insertion in [('let resize_cursor = false', 'let launch_check = LaunchCheck {}'),
                              ('sync_images(mut runner,mut s)', 'inspect_launch(mut launch_check,mut runner,s)'),
                              ('receive.join_ok(); writer.join_ok(); reader.join_ok(); folder.join_ok()', 'verify_launch(launch_check)?')]:
        before, marker, tail = code.partition('priv fn run_ui(')
        require(marker and tail.count(anchor) == 1, ('window observer', anchor))
        code = before + marker + tail.replace(anchor, anchor + '\n        ' + insertion)
    controller.write_text(code)
    manifest = desktop / 'package.blood'
    spec = manifest.read_text().replace('"gnsscope_drop_poll"', '"gnsscope_drop_poll", "gnsscope_window_check"')
    spec = spec.replace('"native/drop_mac.m"', '"native/drop_mac.m", "native/window_qa.m"')
    manifest.write_text(spec)
    subprocess.run(['blood', 'build', 'gnsscope.main', '--release', '--opt', '3', '--all-errors', '--frozen', '-o', root / 'window'],
                    cwd=workspace, timeout=240, check=True)


def exercise(root, binary, repeats):
    subprocess.run([root / 'drop'], check=True, timeout=20)
    for name in ('pending.sqlite3', 'empty.sqlite3', 'empty.sqlite3'):
        launch_check(root / 'window', binary, root / name)
    for name in ('resume-pending.sqlite3', 'resume.sqlite3'):
        resume_check(root / 'window', binary, root / name, name.endswith('pending.sqlite3'))
    db = root / 'window.sqlite3'
    record = json.loads(subprocess.check_output([binary, '--run', db, '--example', 'demo'], timeout=30))
    require(record['phase'] == 'Complete' and record['id'] == 1, record)
    for _ in range(repeats):
        subprocess.run([root / 'window', db], check=True, timeout=90)
    require(json.loads(subprocess.check_output([binary, '--jobs', db])) == [record], 'window changed library')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--repeats', type=int, choices=range(1, 11), default=1)
    parser.add_argument('--build-only', action='store_true', help='Compile both AppKit probes without opening windows')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('requires macOS')
    parent = ROOT / 'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-live-') as tmp:
        root = Path(tmp).resolve()
        build(root)
        if not args.build_only:
            exercise(root, args.binary.resolve(), args.repeats)
