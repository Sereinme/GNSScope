#!/usr/bin/env python3
"""Build a test-only entry point and exercise the actual macOS Blood window."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from blood_qa import ROOT, require


def exercise(root, binary, repeats):
    src = ROOT / 'scripts'
    workspace = shutil.copytree(ROOT / 'blood', root / 'blood')
    desktop = workspace / 'desktop'
    native = desktop / 'native'
    subprocess.run(['clang', '-fobjc-arc', '-Wall', '-Werror', '-framework', 'AppKit', native / 'drop_mac.m',
                    src / 'blood_drop_qa.m', '-o', root / 'drop'], check=True, timeout=45)
    subprocess.run([root / 'drop'], check=True, timeout=20)
    shutil.copyfile(src / 'blood_window_qa.blood', desktop / 'main.blood')
    shutil.copyfile(src / 'blood_window_qa.m', native / 'window_qa.m')
    manifest = desktop / 'package.blood'
    spec = manifest.read_text().replace('"gnsscope_drop_poll"', '"gnsscope_drop_poll", "gnsscope_window_check"')
    spec = spec.replace('"native/drop_mac.m"', '"native/drop_mac.m", "native/window_qa.m"')
    manifest.write_text(spec)
    subprocess.run(['blood', 'build', 'gnsscope.main', '--release', '--opt', '3', '--all-errors', '--frozen', '-o', root / 'window'],
                   cwd=workspace, timeout=240, check=True)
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
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('requires an interactive macOS session')
    parent = ROOT / 'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-live-') as tmp:
        exercise(Path(tmp).resolve(), args.binary.resolve(), args.repeats)
