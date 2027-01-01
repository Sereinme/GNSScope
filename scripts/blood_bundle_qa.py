#!/usr/bin/env python3
"""Verify a signed macOS Blood bundle. With --launch also exercise LaunchServices."""

import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import time

from blood_qa import ROOT, db_session, require


def verify_bundle(app):
    subprocess.run(['codesign', '--verify', '--deep', '--strict', app], check=True, timeout=30)
    contents = app/'Contents'
    binary = contents/'MacOS/GNSScope'
    resources = contents/'Resources'
    info = plistlib.loads((contents/'Info.plist').read_bytes())
    package = (ROOT/'blood/desktop/package.blood').read_text(encoding='utf-8')
    version = re.search(r'^    version: "((\d+\.\d+\.\d+)-blood\.(\d+))"$', package, re.M)
    require(version, 'missing preview version')
    expected = dict(CFBundleIdentifier='org.gnsscope.blood', CFBundleExecutable='GNSScope',
                    CFBundleDisplayName='GNSScope Blood', CFBundleShortVersionString=version[2],
                    CFBundleVersion=f'{version[2]}d{version[3]}', CFBundleIconFile='Workbench.icns')
    for key, value in expected.items():
        require(info.get(key) == value, (key, info.get(key), value))
    for file in ('Workbench.icns', 'OFL.txt', 'PocketSDR-BSD-2-Clause.txt', 'Blood/LICENSE',
                 'Blood/THIRD-PARTY-NOTICES.md', 'Blood/UNICODE-LICENSE.txt'):
        require((resources/file).stat().st_size > 0, file)
    for locale in ('en', 'zh-Hans'):
        messages = plistlib.loads((resources/f'{locale}.lproj/InfoPlist.strings').read_bytes())
        for area in ('DesktopFolder', 'DocumentsFolder', 'DownloadsFolder', 'NetworkVolumes', 'RemovableVolumes'):
            key = f'NS{area}UsageDescription'
            require(messages[key].startswith('GNSScope') and (messages[key] == info[key]) == (locale == 'en'),
                    (locale, key))
    version_text = subprocess.check_output([binary, '--version'], text=True, timeout=10).strip()
    require(version_text == f'GNSScope {version[1]}', version_text)
    print(json.dumps(dict(version=version[1], executable_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                          minimum_macos=info['LSMinimumSystemVersion'])), flush=True)
    return binary


def session(helper, app, db, stage, expected_cursor):
    binary = app/'Contents/MacOS/GNSScope'
    with subprocess.Popen([helper, app, db], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as host:
        try:
            require(host.stdout.readline().strip() == 'ready' and db.is_file(), (stage, 'no window'))
            for command in [('--jobs', db), ('--verify', db, '1'), ('--compare', db, '1,2', '-')]:
                lock = subprocess.run([binary, *command], text=True, capture_output=True, timeout=8)
                require(lock.returncode == 2 and 'Another GNSScope window' in lock.stderr, (stage, lock))
            if stage == 'queue':
                end = time.monotonic() + 20
                while time.monotonic() < end:
                    with db_session(db.as_uri()+'?mode=ro', uri=True) as connection:
                        phase, = connection.execute('SELECT phase FROM jobs WHERE id=1').fetchone()
                    if phase == 'Complete':
                        break
                    require(phase in ('Queued', 'Running'), phase)
                    time.sleep(0.1)
                else:
                    raise TimeoutError('The workbench did not complete the queued demo')
            time.sleep(1)  # Let the window consume the pending replay or final batch before normal quit.
        finally:
            host.stdin.close()
            status = host.wait(timeout=20)
            require(status == 0, (stage, 'LaunchServices helper', status))
    with db_session(db.as_uri()+'?mode=ro', uri=True) as connection:
        require(connection.execute('PRAGMA integrity_check').fetchone() == ('ok',), stage)
        prefs = json.loads(dict(connection.execute('SELECT name,value FROM preferences'))['workbench.v1'])
        checkpoints = [(e['id'], e['location']['epoch']) for e in prefs['checkpoints']]
        if expected_cursor is None:
            require(not prefs['last'] and not checkpoints and not list(db.parent.glob('*.run-*')), stage)
        else:
            require(prefs['last'] == 1 and checkpoints == [(1, expected_cursor)], (stage, checkpoints))
    print(json.dumps(dict(stage=stage, checkpoints=checkpoints)), flush=True)
    return json.loads(subprocess.check_output([binary, '--jobs', db], timeout=10))


def exercise(helper, app, binary, db):
    require(not session(helper, app, db, 'empty', None), 'preview created a run')
    queued = json.loads(subprocess.check_output([binary, '--queue', db, '--example', 'demo'], timeout=10))
    require(queued['phase'] == 'Queued', 'failed to enqueue')
    jobs = session(helper, app, db, 'queue', 119)
    require(len(jobs) == 1 and jobs[0]['phase'] == 'Complete', 'queue failed')
    stats = jobs[0]['summary']
    require([stats[k] for k in ('epochs', 'fixes', 'ranges', 'used')] == [120, 100, 788, 688], stats)
    files = [Path(f'{db}.run-1')/name for name in ('records', 'index')]
    before = [path.read_bytes() for path in files]
    # A nonterminal cursor distinguishes actual restoration from opening at
    # the default end. Clearing last verifies that the new window saved it.
    with db_session(db) as connection:
        prefs = json.loads(dict(connection.execute('SELECT name,value FROM preferences'))['workbench.v1'])
        prefs['last'] = 0
        location = prefs['checkpoints'][0]['location']
        location['epoch'] = 51
        # Previous versions omitted the overlay field. Simulate that saved
        # left pane and a separate explicit bar selection in the right pane.
        panes = location['panes']
        require(panes['left'].pop('levels') == 'Rows', 'new run did not start with rows')
        panes['right']['levels'] = 'Bars'
        connection.execute("UPDATE preferences SET value=? WHERE name='workbench.v1'", (json.dumps(prefs),))
    require(session(helper, app, db, 'restore', 51) == jobs, 'restart changed run')
    with db_session(db.as_uri()+'?mode=ro', uri=True) as connection:
        prefs = json.loads(dict(connection.execute('SELECT name,value FROM preferences'))['workbench.v1'])
        require(prefs['checkpoints'][0]['location']['panes'] == panes, 'restart changed saved C/N0 modes')
    require([path.read_bytes() for path in files] == before, 'restart rewrote archive')
    result = subprocess.check_output([binary, '--verify', db, '1'], timeout=15)
    require(result.strip() == b'Verified 120 epochs', result)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--app', type=Path, default=ROOT/'artifacts/GNSScope Blood.app')
    parser.add_argument('--launch', action='store_true', help='Requires an interactive macOS session')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('requires macOS')
    app = args.app.resolve(strict=True)
    binary = verify_bundle(app)
    if args.launch:
        qa = ROOT/'target/qa'
        qa.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='blood-bundle-', dir=qa) as work:
            helper = Path(work)/'launch'
            subprocess.run(['clang', '-Wall', '-Wextra', '-Werror', '-fobjc-arc', '-framework', 'AppKit',
                            '-framework', 'CoreGraphics', Path(__file__).with_suffix('.m'), '-o', helper],
                           check=True, timeout=45)
            # A repository under Documents requires separate permission for
            # the launched app. Use a fresh sibling of the normal app data.
            with tempfile.TemporaryDirectory(prefix='org.gnsscope.blood.qa-',
                                             dir=Path.home()/'Library/Application Support') as tmp:
                exercise(helper, app, binary, Path(tmp)/'GNSScope'/'独立任务库 #1.sqlite3')
