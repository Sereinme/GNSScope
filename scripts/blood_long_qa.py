#!/usr/bin/env python3
"""Check Blood against the two six-channel Rune long-export fixtures."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

from blood_history_qa import Checks, digest, records, unchanged
from blood_qa import ROOT, db_session, require


PRNS = (3, 10, 25, 26, 28, 32)
VIEWS = ('overview-overlay', 'overview-rows', 'overview-bars', 'tracking', 'observations', 'observation-solo', 'single')


def check_samples(db, run, expected):
    count = missing = epochs = 0
    peak = -math.inf
    by_epoch = []
    for epochs, entry in enumerate(records(db, run), 1):
        require(entry['sample'] == epochs * 6_138_000 and entry['total'] == expected * 6_138_000,
                ('time origin', epochs))
        require(entry['locks'] == 6 and entry['ranges'] == 0 and len(entry['rows']) == 6, ('counts', epochs))
        values = []
        for prn, item in zip(PRNS, entry['rows']):
            channel = item['pilot']
            reading = channel['reading']
            require(item['prn'] == prn and channel['key'] == {'part': 'Q5', 'prn': prn} and
                    channel['state'] == 'Locked' and reading['hz'] == 0 and reading['lock'] == 0.95,
                    ('channel state', epochs, prn))
            if epochs % 257 == 0:
                require(not reading['reported']['cn0'], ('filled missing value', epochs, prn))
                missing += 1
            else:
                level = 75.0 if epochs == 1999 else 30.0 + prn / 3.0 + (epochs % 101) / 123.0
                require(reading['reported']['cn0'] and math.isclose(reading['cn0'], level, rel_tol=1e-14),
                        ('level', epochs, prn, level, reading['cn0']))
                values.append(level)
                peak = max(peak, level)
                count += 1
        if values:
            by_epoch.append(math.fsum(values))
    require(epochs == expected and missing == 6 * (epochs // 257) and count + missing == epochs * 6 and peak == 75,
            (epochs, count, missing, peak))
    return dict(epochs=epochs, observed=count, missing=missing, mean=math.fsum(by_epoch) / count, peak=peak)


def check_views(binary, db, run, root, frames, rounds, before):
    def call(exe, action, *args):
        return subprocess.check_output([exe, '--' + action, db, *map(str, args)],
                                       env=dict(os.environ, BLOOD_THREADS='4'), timeout=240)

    def settings():
        with db_session(db) as c:
            return list(c.execute('SELECT name,value FROM preferences ORDER BY name'))

    saved = settings()
    hashes = {}
    for j, page in enumerate(VIEWS):
        spec = (run, page, 1568, 900, 'zh' if j % 2 else 'en', 'light' if j % 2 else 'dark',
                28, '--epoch', 256 if j % 2 else 1998)
        picture = root / f'{page}.png'
        call(binary, 'render', picture, *spec)
        pixels = picture.read_bytes()
        require(pixels.startswith(b'\x89PNG'), page)
        hashes[page] = hashlib.sha256(pixels).hexdigest()
        if before:
            old = root / f'{page}-before.png'
            call(before, 'render', old, *spec)
            require(old.read_bytes() == pixels, ('changed rendering', page))
    require(len(set(hashes.values())) == len(VIEWS), 'duplicate views')
    print(json.dumps(dict(views=hashes, compared=bool(before))), flush=True)
    names = [('candidate', binary)]
    if before:
        names.append(('before', before))
    times = {tag: {} for tag, _ in names}
    for i in range(rounds):
        for tag, exe in names if i % 2 == 0 else reversed(names):
            result = json.loads(call(exe, 'probe-ui', run, frames))
            require([x['page'] for x in result] == ['Overview', 'Tracking'], result)
            for row in result:
                require(row['frames'] == frames and row['p95_ms'] >= row['median_ms'] > 0, row)
                times[tag].setdefault(row['page'], []).append(row)
            print(json.dumps(dict(build=tag, round=i+1, timing=result)), flush=True)
    require(settings() == saved, 'interaction changed preferences')
    for tag, pages in times.items():
        for page, rows in pages.items():
            print(json.dumps(dict(build=tag, page=page, frames=frames * rounds,
                                  median_ms=statistics.median(r['median_ms'] for r in rows),
                                  max_p95_ms=max(r['p95_ms'] for r in rows),
                                  missed=sum(r['missed'] for r in rows))), flush=True)


def exercise(args, seconds, source, root):
    before = digest(source)
    try:
        checks = Checks(root, args.binary.resolve(), 4)
        run = checks.copy(source, 1, dict(version=2, epochs=seconds * 5))
        result = check_samples(checks.db, run, seconds * 5)
        row = json.loads(checks.call('compare', checks.db, run, '-', '--ecef', '6378137,0,0',
                                     '--origins', 'synthetic'))['rows'][0]
        require(row['prns'] == list(PRNS) and row['publications'] == result['epochs'] and
                row['stats']['cn_count'] == result['observed'] and row['total_fixes'] == 0 and
                math.isclose(row['stats']['mean_cn0_dbhz'], result['mean'], rel_tol=1e-12), row['stats'])
        print(json.dumps(dict(seconds=seconds, **result)), flush=True)
        if seconds == 7200:
            check_views(args.binary.resolve(), checks.db, run, root, args.frames, args.rounds,
                        args.before.resolve() if args.before else None)
        checks.call('verify', checks.db, run)
    finally:
        unchanged(source, before)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--before', type=Path, help='Optional earlier build for identical images and interleaved timings')
    parser.add_argument('--rune', type=Path, required=True, help='Output of scripts/benchmark-comparison-export.py')
    parser.add_argument('--rounds', type=int, default=3)
    parser.add_argument('--frames', type=int, default=60)
    parser.add_argument('--plan', action='store_true')
    args = parser.parse_args()
    if not 1 <= args.rounds <= 20 or not 1 <= args.frames <= 2000:
        parser.error('Use 1–20 rounds and 1–2000 frames')
    sources = {n: args.rune.resolve()/str(n)/'library.sqlite3' for n in (1800, 7200)}
    files = [args.binary, *([args.before] if args.before else [])]
    for n, db in sources.items():
        folder = Path(f'{db}.l5-{n}')
        files.extend([db, *(base/name for base in (folder, folder/'epochs') for name in ('complete', 'offsets', 'records'))])
    missing = [str(p) for p in files if not p.is_file()]
    if args.plan:
        print(json.dumps(dict(seconds=list(sources), missing=missing)))
    else:
        require(not missing, missing)
        qa = ROOT/'target/qa'
        qa.mkdir(parents=True, exist_ok=True)
        for seconds, source in sources.items():
            with tempfile.TemporaryDirectory(prefix='blood-long-', dir=qa) as tmp:
                exercise(args, seconds, source, Path(tmp))
