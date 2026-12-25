#!/usr/bin/env python3
"""Measure six-channel comparison exports in fresh macOS test processes."""
import argparse
import csv
import filecmp
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
from xml.etree import ElementTree

from qa_common import fresh_directory

MODULE = 'workbench::comparison::experiments::indexed_tests::'
PRNS = (3, 10, 25, 26, 28, 32)


def executable():
    command = ['cargo', 'test', '--release', '--locked', '-p', 'gnsscope', '--no-run',
               '--message-format=json-render-diagnostics']
    outputs = subprocess.check_output(command, text=True).splitlines()
    binary, = (m['executable'] for m in map(json.loads, outputs)
               if m.get('executable') and m['target']['name'] == 'gnsscope' and m['profile']['test'])
    return binary


def check_outputs(folder, epochs):
    assert filecmp.cmp(folder / 'json-full', folder / 'json', shallow=False)
    assert filecmp.cmp(folder / 'document', folder / 'stream', shallow=False)
    report = json.loads((folder / 'json').read_bytes())
    assert report['size_px'] == [2400, 1500] and report['dpi'] == 300
    assert report['runs'][0]['settings']['sample_rate_hz'] == 30_690_000
    assert len(report['series']) == 2
    for series, factor in zip(report['series'], [1, 6]):
        assert series['samples'] == epochs * factor
        assert series['status']['missing'] == (epochs // 257) * factor
    # Recompute every raw channel from the fixture, independent of either writer.
    with (folder / 'stream').open(encoding='utf-8', newline='') as f:
        rows = csv.DictReader(f)
        for i in range(1, epochs + 1):
            row = next(rows)
            assert row['role'] == 'trace' and int(row['sample']) == i * 6_138_000
        for i in range(1, epochs + 1):
            for prn in PRNS:
                row = next(rows)
                assert row['role'] == 'input' and int(row['prn']) == prn
                assert int(row['sample']) == i * 6_138_000
                if i % 257 == 0:
                    assert row['status'] == 'missing' and row['y'] == ''
                else:
                    expected = 75. if i == 1999 else 30. + prn / 3. + (i % 101) / 123.
                    assert row['status'] == 'observed' and float(row['y']) == expected, (i, prn, row)
        assert next(rows, None) is None
    paths = ElementTree.parse(folder / 'svg').findall('.//{*}path[@stroke-width="1.7"]')
    assert len(paths) == report['series'][0]['breaks']
    assert sum(len(path.get('d').split()) // 2 for path in paths) <= 6 * 2400
    assert (folder / 'pdf').read_bytes().startswith(b'%PDF-')
    assert struct.unpack('>II', (folder / 'png').read_bytes()[16:24]) == (2400, 1500)
    html = (folder / 'html').read_text(encoding='utf-8')
    results = json.loads(html.split('id="gnsscope-results">', 1)[1].split('</script>', 1)[0])
    run, = results['runs']
    assert run['l5_archive'] == 'V02' and run['epochs'] == epochs
    assert run['statistics']['cn0_count'] == (epochs - epochs // 257) * len(PRNS)
    assert run['statistics']['fixes'] is None and run['matched_fixes'] is None
    assert len(results['figures']) == 10 and html.count('<figure>') == 10
    for figure in results['figures']:
        trace, = figure['series']
        assert trace['samples'] == sum(trace['status'].values()) == epochs
    for key in ('status', 'breaks', 'time_bounds'):
        assert results['figures'][1]['series'][0][key] == report['series'][0][key]
    svg = html.split('<figure>')[2].split('</svg>', 1)[0] + '</svg>'
    # The standalone oracle uses a different label. Compare the plotted geometry.
    embedded = ElementTree.fromstring(svg).findall('.//{*}path[@stroke-width="1.7"]')
    assert [p.attrib for p in embedded] == [p.attrib for p in paths]


def measure(binary, folder, seconds):
    folder.mkdir()
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(folder / 'library.sqlite3'),
               COMPARE_SECONDS=str(seconds), COMPARE_ARCHIVE=str(seconds), LC_ALL='C')
    results = {}
    for mode in ['fixture', 'json-full', 'json', 'svg', 'pdf', 'png', 'document', 'stream', 'html']:
        test = 'prepare_six_channels' if mode == 'fixture' else 'measure_six_channels'
        cmd = ['/usr/bin/time', '-l', binary, '--exact', MODULE + test, '--ignored', '--nocapture']
        output = folder / mode
        with output.with_suffix('.log').open('x') as log:
            subprocess.run(cmd, check=True, stdout=log, stderr=subprocess.STDOUT, timeout=180,
                           env=dict(env, COMPARE_MODE=mode, COMPARE_OUTPUT=str(output), COMPARE_CSV=str(output)))
        raw = output.with_suffix('.log').read_text()
        assert '1 passed' in raw
        if mode == 'fixture':
            continue
        ms, size = re.search(r'export_ms=([\d.]+) bytes=(\d+)', raw).groups()
        assert int(size) == output.stat().st_size
        results[mode] = dict(export_ms=float(ms), bytes=int(size),
                             peak_rss_bytes=int(re.search(r'(\d+)\s+maximum resident set size', raw)[1]))
        print(seconds, mode, results[mode], flush=True)
    check_outputs(folder, seconds * 5)
    return results


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != 'darwin' or not __debug__:
        parser.error('Use macOS with Python assertions enabled')
    folder = fresh_directory(args.out)
    binary = executable()
    results = {s: measure(binary, folder / str(s), s) for s in (1800, 7200)}
    (folder / 'report.json').write_text(json.dumps(results, indent=2) + '\n')
