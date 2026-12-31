#!/usr/bin/env python3
"""Check the native plot exporters against independently decoded archive records."""

import argparse
import base64
import csv
import hashlib
import json
import math
from pathlib import Path
import struct
import tempfile
import xml.etree.ElementTree as ET

from PIL import Image, ImageChops

from blood_history_qa import Checks, compact, digest, legacy, records, unchanged
from blood_qa import ROOT, db_session, require


CHANNEL = dict(Cn0='cn0', Doppler='hz', Dll='error', Pll='pll', Code='code', Lock='lock')
OBSERVATION = dict(Range='range', Residual='residual', Sigma='sigma', VelocityResidual='velocity_residual',
                   Elevation='el', Azimuth='az', Ionosphere='ionosphere', Troposphere='troposphere')
POSITION = ('Counts', 'Path', 'Candidates', 'Height', 'Speed', 'Clock', 'Drift', 'Rms', 'Pdop')
PLOTS = (*CHANNEL, *OBSERVATION, *POSITION, 'Taps', 'Profile', 'Correlators', 'Sqm', 'PromptIQ', 'Acquisition',
         'LagSlice', 'DopplerSlice', 'Spectrum', 'Peak', 'Waterfall', 'Histogram')


def close(value, expected):
    if value is None or expected is None:
        require(value is expected, ('missing value', value, expected))
    else:
        require(math.isclose(value, expected, abs_tol=1e-11, rel_tol=1e-13), (value, expected))


def norm(iq):
    return math.hypot(iq['i'], iq['q'])


def svg(path, metadata):
    root = ET.parse(path).getroot()
    require(root.attrib['viewBox'] == '0 0 960 600', 'SVG dimensions')
    require(json.loads(root.findtext('{*}metadata')) == metadata, 'SVG provenance')
    require(root.find('.//{*}image') is None and root.find('.//{*}text') is None and
            root.find('.//{*}clipPath') is not None and len(root.findall('.//{*}path')) > 40, 'portable vector paths')
    for node in root.iter():
        require(not any(key.endswith('href') for key in node.attrib), 'external SVG reference')
        if metadata['style']['mono']:
            for key in ('fill', 'stroke'):
                color = node.attrib.get(key, '')
                if color.startswith('#'):
                    require(color[1:3] == color[3:5] == color[5:7], ('monochrome SVG', color))


def png(path, mono):
    with Image.open(path) as im:
        require(im.size == (960, 600) and all(abs(v-300) < 0.01 for v in im.info['dpi']), 'PNG resolution')
        rgb = im.convert('RGB')
        r, g, b = rgb.split()
        color = ImageChops.difference(r, g).getbbox() or ImageChops.difference(g, b).getbbox()
        require(bool(color) != mono, 'PNG color mode')
        require(rgb.crop((130, 110, 805, 520)).convert('L').getextrema()[0] < 165, 'blank plot')
        require(rgb.crop((0, 0, 5, 600)).convert('L').getextrema() == (255, 255), 'left edge clipped')


class Plots(Checks):
    def plot(self, name, *args, run=1, stem=None, bad=False):
        path = self.root / ((stem or name)+'.json')
        result = self.call('plot', self.db, run, name, path, *args, bad=bad)
        if bad:
            require(not path.exists(), ('invalid output published', name, args))
            return
        require(json.loads(result) == dict(saved=1, failed=0, conflict=0, cancelled=0), result)
        obj = json.loads(path.read_bytes())
        h = obj['metadata']
        require(h['format'] == 'GNSScope.Blood.plot.v1' and h['diagnostic']['plot'] == name and
                h['sources'][0]['id'] == run, (name, 'wrong selection'))
        require(h['sources'][0]['records_sha256'] == self.hashes[run], (name, 'record digest'))
        require(len(h['curves']) == len(obj['rows']), 'mismatched series')
        return h, obj['rows']

    def diagnostic(self):
        lines = self.call('help').decode().splitlines()
        listing = [name for line in lines if line.lstrip().startswith('Plots ') for name in line.split()[1:]]
        require(sorted(listing) == sorted(PLOTS) and len(PLOTS) == 35, 'uncovered diagnostics')
        a = self.epochs
        rate = self.rate
        for name, key in {**CHANNEL, **OBSERVATION}.items():
            h, data = self.plot(name, '--first', 10, '--end', 103)
            require(h['sources'][0]['declared_origin'] == 'Synthetic' and len(data) == 8, (name, 'source'))
            for series in data:
                require(len(series) == 93, name)
                segment = None
                for row, e in zip(series, a[10:103]):
                    r = next(x for x in e['rows'] if x['prn'] == row['prn'])
                    require(row['sample'] == e['sample'] and row['x'] == e['sample']/rate and
                            row['used'] == r['used'] and row['qualified'] == r['status'], (name, row))
                    c = r['data']
                    value = None
                    if c['state'] == 'Locked' or (c['state'] == 'Weak' and name == 'Cn0'):
                        if name in CHANNEL:
                            value = c['reading'][key]
                            if name == 'Doppler' and r['doppler'] is not None:
                                value = r['doppler']
                        else:
                            value = r.get(key)
                            if value is not None and key in ('az', 'el'):
                                value = math.degrees(value)
                    close(row['y'], value)
                    if value is not None:
                        require(row['break_before'] == (segment != c['segment']), (name, 'arc'))
                        segment = c['segment']
                    else:
                        segment = None
        for name in POSITION:
            h, data = self.plot(name)
            require(len(data[0]) == len(a), name)
            for i, e in enumerate(a):
                c = e['candidates']
                fix = c[c['selected'].lower()] if c['selected'] else None
                if name == 'Counts':
                    require([series[i]['y'] for series in data] == [e['locks'], e['ranges'], fix['count'] if fix else 0], 'counts')
                elif name in ('Candidates', 'Path'):
                    for j, series in enumerate(data):
                        point = c[['raw', 'smoothed', 'kalman'][j]] if name == 'Candidates' else fix
                        require(series[i]['ecef'] == (point and point['ecef']), (name, 'candidate', j, i))
                else:
                    value = None
                    if fix:
                        v = fix['velocity']
                        value = dict(Height=fix['llh']['height'], Speed=v and math.hypot(*v['ecef'].values()),
                                     Clock=1e6*fix['bias'], Drift=v and 1e9*v['drift'], Rms=fix['rms'], Pdop=fix['dop']['pdop'])[name]
                    close(data[0][i]['y'], value)
        h, data = self.plot('Path', '--first', 1, '--end', 35, '--pin', 110, '--x', '-1,1', '--y', '-2,2', stem='pinned')
        require(h['origin'] == a[110]['candidates']['kalman']['ecef'] and len(data[0]) == 34, 'pinned frame or missing ENU rows')
        _, data = self.plot('Cn0', '--x', '4,5', '--y', '0,1', '--prn', 3, stem='crop')
        require([r['sample'] for r in data[0]] == [e['sample'] for e in a if 4 <= e['sample']/rate <= 5] and
                any(r['y'] and r['y'] > 1 for r in data[0]), 'vertical clipping changed data')

    def correlators(self):
        j = 50
        c = next(r['data'] for r in self.epochs[j]['rows'] if r['prn'] == 3)
        d = c['reading']
        arms = [d[k] for k in ('early', 'prompt', 'late')]
        for name in ('Taps', 'Profile', 'Correlators', 'Sqm'):
            opts = ['--epoch', j] if name in ('Taps', 'Profile') else []
            h, rows = self.plot(name, '--prn', 3, *opts)
            require(len(rows) == 3, (name, 'series'))
            if name == 'Profile':
                require(h['correlation']['complex_profile'] and len(rows[0]) == 21, 'complex correlation')
                for i, iq in enumerate(c['profile']):
                    close(rows[0][i]['x'], (i-10)*c['profile_step'])
                    close(rows[0][i]['y'], norm(iq))
                    require([series[i]['y'] for series in rows[1:]] == [iq['i'], iq['q']], 'profile I/Q')
            elif name == 'Sqm':
                left, prompt, right = arms
                close(rows[0][j]['y'], (norm(left)-norm(right))/norm(prompt))
                close(rows[1][j]['y'], (left['i']-right['i'])/prompt['i'])
                close(rows[2][j]['y'], (left['i']+right['i'])/prompt['i'])
                require(all(series[0]['y'] is None for series in rows), 'unlocked SQM')
            else:
                for series, iq in zip(rows, arms):
                    close(series[0 if name == 'Taps' else j]['y'], norm(iq))
                    if name == 'Taps':
                        require(len(series) == 1 and series[0]['iq'] == iq, 'complex correlator')
        h, rows = self.plot('PromptIQ', '--prn', 'G16', '--first', 45, '--end', 68, '--branch', 'data')
        require(h['prn'] == h['diagnostic']['prn'] == 16, 'plot metadata lost the selected satellite')
        require(h['equal'] and len(rows) == 1 and len(rows[0]) == 23 and not h['raw'], 'I/Q interval')
        for e, point in zip(self.epochs[45:68], rows[0]):
            channel = next(r['data'] for r in e['rows'] if r['prn'] == 16)
            require(point['sample'] == e['sample'] and point['component'] == 'Ca', 'I/Q sample clock')
            if channel['state'] == 'Locked':
                z = channel['reading']['prompt']
                require(point['break_before'] and point['iq'] == z and
                        (point['x'], point['y']) == (z['i'], z['q']), 'signed I/Q or connected samples')
            else:
                require(point['x'] is point['y'] is point['iq'] is None, 'unconfirmed I/Q')

    def matrices(self):
        j = 55
        a = self.epochs
        e = a[j]
        h, rows = self.plot('Histogram', '--epoch', j)
        for series, key in zip(rows, ('hist_i', 'hist_q')):
            require([r['y'] for r in series] == e['iq'][key], key)
        for name in ('Spectrum', 'Peak', 'Waterfall'):
            h, rows = self.plot(name, '--epoch', j, '--length', 20, '--reset', j-4)
            n = len(e['spectrum'])
            require(h['spectrum']['unit'] == 'dBFS' and n == h['spectrum']['fft_size'], 'spectrum scale')
            for index, r in enumerate(rows[0]):
                bin_id = index % n
                t = j-19+index//n if name == 'Waterfall' else j
                close(r['x'], (bin_id-n//2)*self.rate/n)
                require(r['bin'] == bin_id and r['sample'] == a[t]['sample'] and r['power'] == a[t]['spectrum'][bin_id], (name, index))
            if name == 'Peak':
                for i, row in enumerate(rows[1]):
                    best = max(a[j-4:j+1], key=lambda v: v['spectrum'][i])
                    require(row['sample'] == best['sample'] and row['y'] == best['spectrum'][i], 'peak clock')
            if name == 'Waterfall':
                require(len(rows[0]) == 20*n and h['spectrum']['limits'] == dict(lo=-100, hi=-20), 'waterfall')
        peak = a[0]['peaks'][0]
        for name in ('Acquisition', 'LagSlice', 'DopplerSlice'):
            h, rows = self.plot(name, '--epoch', 0, '--matrix', 0, '--bin', 289)
            grid = h['grid']
            require(grid['peak'] == max(peak['grid']) and grid['lag'] == peak['lag'] and grid['hz'] == peak['frequency'], 'scan')
            width = peak['columns']
            indices = range(len(peak['grid'])) if name == 'Acquisition' else (
                range(289//width*width, (289//width+1)*width) if name == 'LagSlice' else range(289%width, len(peak['grid']), width))
            require([r['bin'] for r in rows[0]] == list(indices), name)
            for row, at in zip(rows[0], indices):
                require(row['power'] == peak['grid'][at] and row['sample'] == peak['sample'], 'cell power')
                close(row['x'], peak['first_hz']+at//width*peak['step'] if name == 'DopplerSlice' else at%width*peak['period']/width)
                if name != 'Acquisition':
                    close(row['y'], 10*math.log10(max(row['power']/grid['peak'], 1e-6)))
            linear, series = self.plot(name, '--epoch', 0, '--matrix', 0, '--bin', 289, '--linear', stem=name+'-linear')
            require(linear['grid'] == dict(grid, linear=True) and not grid['linear'] and grid['selected'] == 289 and
                    linear['axes'] != h['axes'] and linear['diagnostic']['linear'], 'linear plot metadata')
            require([r['bin'] for r in series[0]] == list(indices), 'linear slice moved')
            for row, source in zip(series[0], rows[0]):
                require(row['x'] == source['x'] and row['power'] == source['power'], 'linear grid changed source data')
                close(row['y'], source['y'] if name == 'Acquisition' else source['power']/grid['peak'])

    def batches(self):
        sizes = ['--width', 960, '--height', 600]
        for name in ('Sqm', 'PromptIQ', 'Waterfall', 'Profile', 'Study', 'Acquisition'):
            out = self.root / f'{name} 图表.json'
            cmd = ['figure', self.db, '1,2', out, '--metric', 'Cn0', '--x', '4,5'] if name == 'Study' else [
                'plot', self.db, 1, name, out, '--epoch', 50, '--length', 12] if name == 'Waterfall' else [
                'plot', self.db, 1, name, out, '--prn', 3, '--mono']
            if name == 'Acquisition':
                cmd = ['plot', self.db, 1, name, out, '--epoch', 0, '--matrix', 0, '--bin', 289, '--linear']
            result = json.loads(self.call(*cmd, *sizes, '--batch', '--zh'))
            manifest = json.loads(out.read_bytes())
            require(manifest['counts'] == result == dict(saved=5, failed=0, conflict=0, cancelled=0) and
                    manifest['schema'] == 'GNSScope.Blood.batch.v1' and not manifest['overwrite'], name)
            files = {v['format']: self.root/v['file'] for v in manifest['items']}
            require(set(files) == {'svg', 'png', 'pdf', 'csv', 'json'} and all(p.stat().st_size for p in files.values()), 'files')
            data = json.loads(files['json'].read_bytes())
            h = data['metadata']
            require(manifest['figures'] == [h] and h['zh'], 'batch identity')
            svg(files['svg'], h)
            png(files['png'], h['style']['mono'])
            with files['csv'].open(newline='') as f:
                table = list(csv.DictReader(f))
            expected = [row for line in data['rows'] for row in line]
            require(len(table) == len(expected), 'CSV row count')
            if name == 'PromptIQ':
                paths = ET.parse(files['svg']).findall('.//{*}g[@data-run]/{*}path')
                dots = ''.join(p.attrib['d'] for p in paths)
                require(dots.count('M') == dots.count('L') == sum(r['iq'] is not None for r in expected),
                        'prompt scatter connected observations or lost points')
            for entry, row in zip(table, expected):
                require(None not in entry and len(entry) == (43 if name == 'Acquisition' else 39) and entry['source_kind'] == 'simulated' and
                        int(entry['sample']) == row['sample'], 'CSV column alignment')
                if name == 'Acquisition':
                    require(entry['matrix_index'] == '0' and entry['selected'] == str(row['bin'] == 289).lower() and
                            entry['power_unit'] == 'linear', 'CSV original grid selection')
                    close(float(entry['peak_ratio']), h['grid']['ratio'])
                    if row['power']:
                        close(float(entry['relative_db']), 10*math.log10(row['power']/h['grid']['peak']))
                    else:
                        require(entry['relative_db'] == '-Inf', 'zero acquisition power')
                for key in ('x', 'y', 'power'):
                    close(float(entry[key]) if entry[key] else None, row[key])
            if name == 'Study':
                require({v['role'] for v in table} == {'trace', 'input'} and h['metric'] == 'Cn0', 'experimental inputs')
                require(all(4 <= float(row['x']) <= 5 for row in table), 'experiment range')
            original = out.read_bytes()
            self.call(*cmd, '--batch', bad=True)
            require(original == out.read_bytes(), 'manifest replaced')
        out = self.root/'all.json'
        conflict = self.root/'all-cn0.svg'
        conflict.write_bytes(b'keep')
        result = json.loads(self.call('figure', self.db, '1,2', out, '--all-plots', '--x', '3,7', '--y', '35,50', *sizes))
        require(result == dict(saved=9, failed=0, conflict=1, cancelled=0) and conflict.read_bytes() == b'keep', 'conflict')
        for h in json.loads(out.read_bytes())['figures']:
            require((h['style']['horizontal'] is None) == (h['metric'] == 'Path') and
                    (h['style']['vertical'] is not None) == (h['metric'] == 'Cn0'), 'incompatible coordinates')

    def historic(self):
        original = self.root/'rune.sqlite3'
        epochs = legacy(original)
        grid = struct.pack('<4B5I15f', 1, 4, 1, 0, 0, 3, 3, 1, 0, -125, 25, 75, 0, 12, 400, 1, 2, 3, 9, 2, 3, 0, 1, 2)
        epochs[0]['telemetry']['acq_grids'] = [base64.urlsafe_b64encode(grid).rstrip(b'=').decode()]
        for j, e in enumerate(epochs):
            if j != 4:
                e['spectrum_dbfs'] = [-20, -60, -80, -70]
            profile = dict(grid='fine', iq=[[-1, 2], [2, 0], [1, 0]])
            if j != 2:
                profile['sides_i'] = [-3, 1]
            e['telemetry']['tracks'] = [dict(prn=4, code_phase_chips=0, dll_error=0, pll_lock=1, early=5, late=1,
                                              prompt=[0, 2] if j == 3 else [2, 0], profile=profile)]
            if j == 5:
                e['telemetry']['satellites'][0]['channel'] = 'Suspect'
        with db_session(original) as con:
            con.execute('UPDATE analysis_runs SET snapshot=? WHERE id=1', (compact(dict(samples=0, scans=3, epochs=epochs)),))
        before = digest(original)
        run = self.copy(original, 1, dict(epochs=7, grids=1, pvt_epochs=4, fixes=2))
        self.hashes[run] = hashlib.sha256(Path(f'{self.db}.run-{run}/records').read_bytes()).hexdigest()
        h, rows = self.plot('Sqm', '--prn', 4, run=run, stem='old-sqm')
        require(h['histories'][0]['id'] == 1 and [series[0]['y'] for series in rows] == [2, -2, -1], 'signed I arms')
        require([series[2]['y'] for series in rows] == [2, None, None] and rows[1][2]['status'] == 'NoProfile', 'unsigned I arms')
        require([series[3]['y'] for series in rows] == [2, None, None] and rows[1][3]['status'] == 'Undefined', 'zero denominator')
        require(all(series[5]['y'] is None and series[5]['status'] == 'Weak' for series in rows), 'weak correlation')
        _, rows = self.plot('PromptIQ', '--prn', 4, run=run, stem='old-prompt')
        require(rows[0][3]['x'] == 0 and rows[0][3]['y'] == 2 and rows[0][5]['iq'] is None, 'zero or weak prompt')
        h, rows = self.plot('PromptIQ', '--prn', 4, '--raw', run=run, stem='old-raw-prompt')
        require(h['raw'] and rows[0][5]['status'] == 'Weak' and rows[0][5]['x'] == 2 and rows[0][5]['y'] == 0, 'raw I/Q')
        weak = ('--epoch', 5, '--prn', 4, '--branch', 'data')
        self.plot('Profile', *weak, run=run, stem='weak-locked', bad=True)
        h, rows = self.plot('Profile', *weak, '--raw', run=run, stem='weak-raw')
        info = h['correlation']
        require(not info['locked'] and info['complex_profile'] and info['step_chip'] == 0.05 and
                not any(x is not None for x in info['sqm'].values()), 'weak profile provenance')
        require([p['x'] for p in rows[0]] == [-0.05, 0, 0.05] and
                [p['y'] for p in rows[1]] == [-1, 2, 1] and [p['y'] for p in rows[2]] == [2, 0, 0] and
                all(p['status'] == 'Weak' for series in rows for p in series), 'raw weak I/Q')
        _, rows = self.plot('Height', run=run, stem='old-height')
        require([r['y'] for r in rows[0]] == [None, None, 0, None, 0, None, None] and
                rows[0][3]['status'] == 'NotSampled' and not rows[0][4]['break_before'], 'held solution')
        _, rows = self.plot('Waterfall', run=run, stem='old-waterfall')
        require(len(rows[0]) == 28 and all(r['status'] == 'Missing' and r['power'] is None for r in rows[0][16:20]), 'FFT gap')
        h, rows = self.plot('Acquisition', run=run, stem='old-matrix')
        require(h['grid']['nonuniform'] and [r['y'] for r in rows[0][::3]] == [-125, 25, 75] and
                rows[0][3]['cell'] == dict(lo=-50, hi=50), 'nonuniform frequency cells')
        close(rows[0][2]['x']/rows[0][1]['x'], 400/12)
        for name, bins in [('LagSlice', [3, 4, 5]), ('DopplerSlice', [1, 4, 7])]:
            meta, series = self.plot(name, '--linear', '--bin', 4, run=run, stem='old-'+name)
            require(meta['grid']['selected'] == 4 and [r['bin'] for r in series[0]] == bins, 'irregular grid slice')
            for row, index in zip(series[0], bins):
                close(row['x'], rows[0][index]['x' if name == 'LagSlice' else 'y'])
                close(row['y'], rows[0][index]['power']/h['grid']['peak'])
        table = self.root / 'original-grid.csv'
        self.call('plot', self.db, run, 'Acquisition', table, '--bin', 4)
        with table.open(newline='') as f:
            cells = list(csv.DictReader(f))
        require(cells[6]['relative_db'] == '-Inf' and len(cells) == 9 and cells[4]['selected'] == 'true', 'irregular CSV')
        unchanged(original, before)

    def failures(self):
        for i, (name, *opts) in enumerate((('Sqm',), ('Cn0', '--branch', 'pilot'), ('Range', '--prn', 33),
                                          ('Cn0', '--prn', 'C03'), ('Cn0', '--prn', 'G03,07'),
                                          ('PromptIQ', '--prn', 3, '--epoch', 1), ('Sqm', '--prn', 3, '--raw'),
                                          ('Taps', '--epoch', 0, '--prn', 3), ('Path', '--pin', 0), ('Path', '--x', '1,1'),
                                          ('Path', '--y', 'NaN,1'), ('Path', '--width', 9000), ('Path', '--stroke', 0),
                                          ('Counts', '--origin', 'recorded'), ('Waterfall', '--length', 129),
                                          ('Waterfall', '--epoch', 4, '--reset', 5), ('Histogram', '--first', 3),
                                          ('LagSlice', '--bin', 10**7), ('Acquisition', '--matrix', 99), ('Height', '--linear'),
                                          ('Speed', '--end', 121), ('Speed', '--first', 10, '--end', 10))):
            self.plot(name, *opts, stem=f'invalid-{i}', bad=True)
        out = self.root/'overwrite.svg'
        out.write_bytes(b'existing')
        self.call('plot', self.db, 1, 'Height', out, bad=True)
        require(out.read_bytes() == b'existing', 'single export overwrote a file')
        # A damaged last record must stop the export even for an early selection.
        path = Path(f'{self.db}.run-2/records')
        with path.open('r+b') as archive:
            archive.seek(-1, 2)
            value = archive.read(1)[0]
            archive.seek(-1, 2)
            archive.write(bytes([value ^ 1]))
        self.plot('Spectrum', '--epoch', 0, run=2, stem='corrupt', bad=True)

    def verify(self):
        self.hashes = {}
        for i in (1, 2):
            run = json.loads(self.call('run', self.db, '--example', 'demo'))
            require(run['id'] == i and run['phase'] == 'Complete', 'demo')
            self.rate = run['config']['rate']
            self.hashes[i] = hashlib.sha256(Path(f'{self.db}.run-{i}/records').read_bytes()).hexdigest()
        self.epochs = list(records(self.db, 1))
        self.diagnostic()
        self.correlators()
        self.matrices()
        self.batches()
        self.historic()
        self.failures()
        self.call('verify', self.db, 1)
        print(json.dumps(dict(commands=self.total, diagnostics=len(PLOTS), experiments=10, formats=5, threads=self.env['BLOOD_THREADS'])))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--threads', type=int, default=4)
    args = parser.parse_args()
    (ROOT/'target/qa').mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT/'target/qa', prefix='blood-paper-') as tmp:
        Plots(Path(tmp), args.binary.resolve(), args.threads).verify()
