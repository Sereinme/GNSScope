#!/usr/bin/env python3
"""Select GNSScope QA checks, inspect prerequisites, and retain isolated evidence."""
import argparse
from dataclasses import dataclass, replace
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

import qa_common as qa

SCRIPTS = Path(__file__).resolve().parent
PYTHON = (sys.executable, '-B')
BUILD = Path(os.environ.get('CARGO_TARGET_DIR', qa.ROOT / 'target')).resolve() / 'release'
EXE = '.exe' if os.name == 'nt' else ''
GROUPS = {
    'source': ('fmt', 'rust', 'clippy', 'python'),
    'desktop': ('smoke', 'native'),
    'history': ('replay', 'signals', 'workspace', 'exports'),
    'receiver': ('cttc', 'stream'),
    'l2c-full': ('l2c', 'l2c-ui', 'l2c-core', 'l2c-export'),
    'l5': ('l5-strict', 'l5-research', 'l5-l1-reference'),
}


@dataclass(frozen=True)
class Check:
    command: tuple
    files: tuple = ()
    executables: tuple = ()
    mac: bool = False
    summary: str = ''
    dependencies: tuple = ()
    min_tests: int = 4


def catalog(args, out):
    """Describe the same commands for planning and execution. Do not load recordings here."""
    binary, library = args.binary, args.library
    l1 = qa.LABSAT / 'File_L1C(A).dat'
    l2 = qa.LABSAT / 'File_L2C.dat'
    l5 = qa.LABSAT / 'File_L5.dat'
    component = BUILD / 'examples' / ('component_iq' + EXE)
    component_check = (*PYTHON, SCRIPTS / 'check-component-iq.py', '--binary', component)
    l1c = BUILD / 'examples' / ('l1c_pvt' + EXE)
    l1c_check = (*PYTHON, SCRIPTS / 'check-l1c.py', '--binary', l1c)
    skydel = Path(os.environ.get('GNSSCOPE_FGI_L1C', qa.FIXTURES / 'data/l1c')).resolve()
    skydel_iq = skydel / qa.FGI_L1C_IQ
    skydel_files = tuple(skydel / name for name in qa.FGI_L1C)
    ldpc = Path(os.environ.get('GNSSCOPE_CNAV2_LDPC', qa.LEGACY / 'signals/sdr_ldpc.c')).resolve()
    b1i = BUILD / 'examples' / ('b1i_pvt' + EXE)
    b1i_dir = Path(os.environ.get('GNSSCOPE_B1I_DIR', qa.FIXTURES / 'data/b1i')).resolve()
    sjtu = b1i_dir / 'SJTU_Beidou2-B1.dat'
    bkg = b1i_dir / 'BRDC00WRD_R_20172400000_01D_CN.rnx.gz'
    fgi = Path(os.environ.get('GNSSCOPE_FGI_B1I', b1i_dir / 'rawData_BeiDouB1_Chapter5_7.dat')).resolve()
    b1i_check = (*PYTHON, SCRIPTS / 'check-b1i.py', '--binary', b1i)
    cases = ('l1c-motion', 'b1i-sjtu', 'b1i-rollover', 'l1c-no-nav')
    evidence = args.component_results or out

    def component_files(names):
        for case in names:
            if case not in ('l1c-no-nav', 'l1c-skydel'):
                yield evidence / case / f'{case[:3]}.iq'
            yield evidence / case / 'summary.json'
            for name in ('epochs.csv', 'observations.csv', 'frames.csv'):
                yield evidence / case / 'parallel' / name

    pocket = Path(os.environ.get('S1_REFERENCE', qa.LEGACY / 'signals/pocket.py'))
    legacy = (qa.DEMO, qa.L1, qa.OBSERVATIONS, qa.CM, l2)
    version = ('--expect-version', args.expect_version) if args.expect_version else ()
    events = ('--event-replay-library', args.event_replay_library) if args.event_replay_library else ()
    reference = ('--reference', args.reference) if args.reference else ()
    refs = tuple(args.reference / n for n in ('Q5_28.csv', 'I5_cnav.csv')) if reference else ()
    truth = ('--truth', args.truth) if args.truth else ()
    cttc = qa.cttc_iq()
    recording = (cttc, cttc.with_name('brdc0940.13n'))
    # Pair fresh outputs in the full run. Individual checks accept prior evidence.
    full = 'l2c-full' in args.checks
    db = out / 'l2c/runs.sqlite3' if full else args.l2c_library
    csv = out / 'l2c/recording-restart/l2c.csv' if full else args.desktop
    generate = full or 'l2c-core' in args.checks
    core_dependency = ('l2c-core',) if generate else ()
    epochs = out / 'epochs.csv' if generate else args.epochs
    obs = out / 'obs.csv' if generate else args.obs
    s4 = args.s4_reference
    reference_files = tuple(s4 / f'G{prn:02}_{kind}.csv' for prn in (3, 10, 25, 26, 28, 29, 31, 32)
                            for kind in ('frames', 'track'))
    labsat_2023 = qa.FIXTURES / 'data/202306202155/Data202306202155(2).dat'
    dynamic = Path(os.environ.get('GNSSCOPE_L1_DYNAMIC', qa.FIXTURES / 'target/l1-truth')).absolute()
    packed = Path(os.environ.get('GNSSCOPE_LS4_DIR', qa.FIXTURES / 'data/gps_sim')).absolute()
    pairs = (Path(os.environ.get('GNSSCOPE_LS4_L1', dynamic / 'five.LS4')).absolute(),
             packed / 'GPS_L2C_STATIC_200S_10P23MSPS_IQ8', packed / 'GPS_L5_STATIC_200S_30P69MSPS_IQ8')

    def ignored(test, files, count):
        return Check(('cargo', 'test', '--release', '--locked', '-p', 'gnss-core', '--test', test,
                      '--', '--ignored', '--nocapture', '--test-threads=1'), files, summary='recorded', min_tests=count)

    def desktop(name, script, *flags, files=(), tools=(), mac=True, output='--out', summary='json', dependencies=()):
        command = (*PYTHON, SCRIPTS / f'check-{script}.py', '--binary', binary, *flags, output, out / name)
        return Check(command, files, (binary, *tools), mac, summary, dependencies)

    checks = {
        'fmt': Check(('cargo', 'fmt', '--all', '--check')),
        'rust': Check(('cargo', 'test', '--release', '--workspace', '--locked', '--lib', '--bins'), summary='cargo'),
        'rust-workspace': Check(('cargo', 'test', '--release', '--workspace', '--locked', '--', '--show-output'),
                                (*recording, cttc.with_suffix('.nmea')), summary='recorded'),
        'clippy': Check(('cargo', 'clippy', '--release', '--workspace', '--locked', '--all-targets', '--', '-D', 'warnings')),
        'python': Check((*PYTHON, '-m', 'unittest', 'discover', '-s', 'scripts', '-p', 'test_*.py'), summary='unittest'),
        'smoke': desktop('smoke', 'release-smoke', *version, mac=False, output='--output-dir', summary='smoke'),
        'native': desktop('native', 'rune-workbench', *events, files=events[1:], mac=False,
                          output='--output-dir', summary='native'),
        'draft': desktop('draft', 'analysis-draft', *(['--previous', args.previous] if args.previous else []),
                         files=tuple(p for iq in (l1, l2, l5) for p in (iq, iq.with_suffix('.ini'))),
                         tools=(args.previous,) if args.previous else ()),
        'windows-frame': desktop('windows-frame', 'windows-frame', mac=False, output='--output-dir',
                                 files=(qa.ROOT / 'packaging/windows/GNSScope.ico', SCRIPTS / 'windows-accessibility.ps1')),
        'replay': desktop('replay', 'replay-interaction', files=(l1, l1.with_suffix('.ini'))),
        'l1-clock': desktop('l1-clock', 'l1-clock', files=(l1, l1.with_suffix('.ini'))),
        'profile': desktop('profile', 'tracking-profile', '--library', args.profile_library, files=(args.profile_library,)),
        'signals': desktop('signals', 'signal-replay', files=(*legacy, l2.with_suffix('.ini'))),
        'workspace': desktop('workspace', 'u3-workspace', '--library', library, files=(library,)),
        'exports': desktop('exports', 'u4-export', '--library', library, '--experiment-report', *version, files=(library,)),
        'long-exports': Check((*PYTHON, SCRIPTS / 'benchmark-comparison-export.py', '--out', out / 'long-exports'),
                              mac=True, summary='long'),
        'l2c': desktop('l2c', 'l2c-pvt', files=(*legacy, qa.MIXED)),
        'cnav-quality': desktop('cnav-quality', 'cnav-quality', '--l2c', l2, '--l5', l5, files=(l2, l5)),
        'cnav-tuning': desktop('cnav-tuning', 'cnav-tuning', '--l2c', l2, '--l5', l5, files=(l2, l5)),
        'cnav-filters': desktop('cnav-filters', 'cnav-filters', '--l2c', l2, '--l5', l5,
                                '--healthy-iq', args.healthy_iq, '--truth', args.truth,
                                files=(l2, l5, args.healthy_iq, args.truth)),
        'l2c-ui': desktop('l2c-ui', 'l2c-interaction', '--library', db, files=(l2, l2.with_suffix('.ini'), db),
                          dependencies=('l2c',) if full else ()),
        'l2c-core': Check((args.l2c_core, l2, out / 'obs.csv'), (l2,), (args.l2c_core,), summary='core'),
        'l2c-export': Check((*PYTHON, SCRIPTS / 'check-l2c-export.py', '--desktop', csv,
                             '--epochs', epochs, '--obs', obs, '--require-sigma', '--self-test'),
                            (csv, epochs, obs), summary='stdout',
                            dependencies=('l2c', 'l2c-core') if full else core_dependency),
        's4': Check((*PYTHON, SCRIPTS / 's4_reference_compare.py', '--reference', s4, '--epochs', epochs,
                     '--observations', obs, '--out', out / 's4'),
                    (epochs, obs, s4 / 'availability.json', *reference_files), summary='s4',
                    dependencies=core_dependency),
        'upgrade': desktop('upgrade', 'update-library', '--previous', args.previous, '--library', args.upgrade_library,
                           *version, files=(args.upgrade_library,), tools=(args.previous,), mac=False),
        'l5-healthy': desktop('l5-healthy', 'l5-workbench', '--iq', args.healthy_iq, '--healthy', *truth,
                              files=(args.healthy_iq, *truth[1:])),
        'l5-archive': Check((*PYTHON, SCRIPTS / 'l5_archive_check.py', '--out', out / 'l5-archive'),
                            mac=True, summary='json'),
        'l5-faults': Check((*PYTHON, SCRIPTS / 'check-l5-write-failures.py', '--gnsscope', binary,
                            '--l5-replay', args.l5_replay, '--out', out / 'l5-faults'),
                           executables=(binary, args.l5_replay, args.l5_replay.with_name('l5_navigation' + EXE)),
                           mac=True, summary='json'),
        'cttc': Check(('cargo', 'test', '--release', '--locked', '-p', 'gnss-core', '--test', 'streaming_runner_real',
                       '--', '--include-ignored', '--test-threads=1', '--nocapture'), recording, summary='recorded'),
        'stream': Check((*PYTHON, SCRIPTS / 'benchmark-receiver.py', '--workload', 'stream', '--out', out / 'stream'),
                        (*recording, Path(os.environ.get('GNSSCOPE_LABSAT4_IQ', l1)).resolve()), summary='stream'),
        's1': Check(('bash', SCRIPTS / 's1_replay.sh', '--reference', qa.LEGACY / 'signals/pocket.py'),
                    (l2, l5, qa.LEGACY / 'signals/pocket.py'), summary='s1'),
        'component-codes': Check((*PYTHON, SCRIPTS / 'component_reference.py', '--out', out / 'component-codes'),
                                 (pocket,), summary='json'),
        'component-iq': Check((*component_check, '--out', out / 'component-iq'),
                              (pocket,), (component,), summary='json'),
        'l1c-sky': Check((*component_check, '--sky', l1, '--out', out / 'l1c-sky'),
                         (pocket, l1, l1.with_suffix('.ini')), (component,), summary='json'),
        'l1c-motion': Check((*l1c_check, '--ldpc', ldpc, '--reference', s4, '--out', out / 'l1c-motion'),
                            (ldpc, pocket, s4 / 'manifest.sha256', *reference_files[::2]), (l1c,), summary='json'),
        'l1c-no-nav': Check((*l1c_check, '--sky', l1, '--out', out / 'l1c-no-nav'),
                            (l1, l1.with_suffix('.ini')), (l1c,), summary='json'),
        'l1c-skydel': Check((*l1c_check, '--skydel', skydel, '--out', out / 'l1c-skydel'),
                            skydel_files, (l1c,), summary='json'),
        'l1c-skydel-ui': desktop('l1c-skydel-ui', 'component-workbench', '--results', evidence,
                                 '--skydel', skydel_iq,
                                 files=(skydel_iq, *component_files(('l1c-skydel',))),
                                 dependencies=() if args.component_results else ('l1c-skydel',)),
        'b1i-sjtu': Check((*b1i_check, '--case', 'sjtu', '--input', sjtu, '--out', out / 'b1i-sjtu'),
                          (sjtu, sjtu.with_suffix('.sdrx')), (b1i,), summary='json'),
        'b1i-fgi': Check((*b1i_check, '--case', 'fgi', '--input', fgi, '--out', out / 'b1i-fgi'),
                         (fgi,), (b1i,), summary='json'),
        'b1i-fgi-full': Check((*b1i_check, '--case', 'fgi-full', '--input', fgi, '--out', out / 'b1i-fgi-full'),
                              (fgi, pocket), (b1i,), summary='json'),
        'b1i-rollover': Check((*b1i_check, '--case', 'rollover', '--input', bkg, '--out', out / 'b1i-rollover'),
                              (bkg, pocket), (b1i,), summary='json'),
        'component-ui': desktop('component-ui', 'component-workbench', '--results', evidence, '--sky', l1,
                                files=(l1, l1.with_suffix('.ini'), *component_files(cases)),
                                dependencies=() if args.component_results else cases),
        'b1i-fgi-ui': desktop('b1i-fgi-ui', 'component-workbench', '--results', evidence, '--fgi',
                              files=tuple(component_files(('b1i-fgi-full',))),
                              dependencies=() if args.component_results else ('b1i-fgi-full',)),
        'l1-dynamic': ignored('l1_dynamic_time', tuple(dynamic / f for f in ('five.dat', 'circle.csv', 'five.csv')), 1),
        'ls4': ignored('labsat4_packed', tuple(p.with_suffix(s) for p in pairs for s in ('.LS4', '.dat', '.ini')), 3),
        'labsat-2023': Check(('cargo', 'test', '--release', '--locked', '-p', 'gnss-core', '--no-fail-fast',
                              '--test', 'labsat_int8_real', '--test', 'acquisition_benchmark', '--', '--ignored', '--nocapture'),
                             (Path(os.environ.get('GNSSCOPE_LABSAT_2023_IQ', labsat_2023)).resolve(),), summary='recorded'),
    }
    for name in GROUPS['l5']:
        policy = name[3:].replace('-', '_')
        files = (l5, *refs, l2) if policy == 'strict' else (l5, *refs)
        comparison = ('--l2c-iq', l2) if policy == 'strict' else ()
        checks[name] = desktop(name, 'l5-workbench', '--iq', l5, '--policy', policy, *comparison, *reference, files=files)
    return checks


def packed_inputs(check):
    """Match Recording::inspect and record the actual INI spelling in the report."""
    files = list(check.files)
    for index in range(2, len(files), 3):
        ini = files[index]
        if ini.parent.is_dir():
            matches = [p for p in ini.parent.iterdir() if p.name.lower() == ini.name.lower()]
            qa.require(len(matches) <= 1, f'Ambiguous LabSat 4 INI for {ini.stem}')
            if matches:
                files[index] = matches[0]
    return replace(check, files=tuple(files))


def prerequisites(name, check, planned=()):
    if name == 'windows-frame' and sys.platform != 'win32':
        return 'not_run', ['requires Windows']
    if (check.mac and sys.platform != 'darwin') or (name in ('stream', 's1') and os.name != 'posix'):
        return 'not_run', ['requires macOS' if check.mac else 'requires POSIX']
    missing = [str(p) for p in (*check.files, *check.executables) if p is not None and p not in planned and not p.is_file()]
    aliases = {('upgrade', '--library'): '--upgrade-library', ('l2c-ui', '--library'): '--l2c-library',
               ('profile', '--library'): '--profile-library',
               ('l5-healthy', '--iq'): '--healthy-iq', ('s4', '--observations'): '--obs'}
    for i, arg in enumerate(check.command):
        if arg is None:
            flag = check.command[i - 1]
            missing.append(aliases.get((name, flag), flag))
    if (check.command[0] == 'cargo' or name in ('stream', 'long-exports', 'l5-archive', 'component-codes')) and not shutil.which('cargo'):
        missing.append('cargo')
    if name in ('stream', 'l2c', 'l5-archive') and not shutil.which('git'):
        missing.append('git')
    if name == 'windows-frame' and not shutil.which('powershell.exe'):
        missing.append('powershell.exe')
    if name == 'l5-archive':
        missing.extend(tool for tool in ('rustfmt', 'sandbox-exec') if not shutil.which(tool))
        if os.environ.get('L5_ARCHIVE_V01'):
            archive = Path(os.environ['L5_ARCHIVE_V01'])
            missing.extend(str(archive / p) for p in ('complete', 'epochs/complete') if not (archive / p).is_file())
    if name == 'l5-faults' and not Path('/usr/bin/hdiutil').is_file():
        missing.append('hdiutil')
    if name == 's1':
        missing.extend(tool for tool in ('bash', 'shasum') if not shutil.which(tool))
    if name in ('python', 's1', 's4', 'b1i-sjtu', 'b1i-fgi', 'b1i-fgi-full', 'l1c-motion', 'l1c-skydel'):
        missing.extend(module for module in ('numpy', 'scipy') if not importlib.util.find_spec(module))
    if name in ('component-codes', 'component-iq', 'l1c-sky', 'b1i-rollover') and not importlib.util.find_spec('numpy'):
        missing.append('numpy')
    if name in ('component-ui', 'b1i-fgi-ui', 'l1c-skydel-ui') and not importlib.util.find_spec('PIL'):
        missing.append('Pillow')
    if name in ('python', 'l1c-motion', 'l1c-skydel') and sys.version_info < (3, 11):
        missing.append('Python 3.11+')
    if missing:
        return 'missing', missing
    if name in ('l1c-skydel', 'l1c-skydel-ui'):
        for path in check.files:
            if path.name in qa.FGI_L1C:
                size, expected = path.stat().st_size, qa.FGI_L1C[path.name][0]
                if size != expected:
                    return ('missing' if size < expected else 'failed'), [f'{path} has {size} bytes, need {expected}']
    if name in ('b1i-fgi', 'b1i-fgi-full'):
        size = check.files[0].stat().st_size
        minimum = qa.FGI_B1I_PREFIX if name == 'b1i-fgi' else qa.FGI_B1I_BYTES
        if size < minimum:
            return 'missing', [f'{check.files[0]} has {size} bytes, need {minimum}']
        if name == 'b1i-fgi-full' and size != minimum:
            return 'failed', [f'Expected exactly {minimum} bytes, got {size}']
    for path in check.executables:
        if not os.access(path, os.X_OK):
            return 'failed', [f'Not executable: {path}']
    for path in check.files:
        if path not in planned and path.suffix == '.sqlite3':
            qa.checkpointed(path)
    if name in ('workspace', 'exports'):
        qa.four_run_digest(check.files[0])
    if name in ('replay', 'l1-clock'):
        qa.replay_metadata(check.files[0])
    if name == 'upgrade':
        db = check.files[0].resolve()
        if not any(p.is_dir() for p in db.parent.glob(db.name + '.l5-*')):
            return 'missing', [f'{db}.l5-*/']
    return 'ready', []


def check_result(check, folder, log):
    if not check.summary:
        return
    if check.summary in ('native', 'smoke'):
        text = log.read_text(encoding='utf-8', errors='replace')
        if check.summary == 'native':
            match = re.search(r'^(\d+) native rendering checks passed$', text, re.M)
            qa.require(match is not None, 'Missing native rendering summary')
            expected = int(match[1])
        else:
            qa.require('GNSScope release smoke passed.' in text, 'Missing smoke summary')
            expected = len(re.findall(r'^\S+: \d+x\d+ at [\d.]+x in [\d.]+s$', text, re.M))
        trees = list(folder.rglob('*.tree.json'))
        qa.require(len(trees) == expected > 0, 'Unexpected number of render trees')
        for tree in trees:
            png = tree.with_suffix('').with_suffix('.png')
            qa.require(tree.stat().st_size and png.stat().st_size, f'Missing native evidence for {tree.name}')
        return {'renders': expected}
    if check.summary == 's1':
        qa.require((folder / 'summary.md').read_text(encoding='utf-8').startswith('# S1 PASS '),
                   'Missing signal reference verification')
        return
    if check.summary == 'core':
        qa.require(all((folder.parent / f).stat().st_size for f in ('epochs.csv', 'obs.csv')),
                   'Missing L2C epochs or observations')
        return
    if check.summary in ('recorded', 'cargo'):
        text = log.read_text(encoding='utf-8', errors='replace')
        counts = re.findall(r'^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored', text, re.M)
        passed = sum(int(p) for p, _ in counts)
        qa.require(passed > 0, 'Missing Rust test results')
        if check.summary == 'recorded':
            qa.require('SKIP' not in text and passed >= check.min_tests, 'Incomplete receiver regression')
        return {'passed': passed, 'ignored': sum(int(i) for _, i in counts)}
    if check.summary == 'unittest':
        text = log.read_text(encoding='utf-8', errors='replace')
        result = re.search(r'^Ran (\d+) tests? in .+\n\s*OK(?: \(skipped=(\d+)\))?$', text, re.M)
        qa.require(result and int(result[1]) > 0, 'Missing Python test results')
        skipped = int(result[2] or 0)
        qa.require(skipped < int(result[1]), 'No Python tests executed')
        return {'passed': int(result[1]) - skipped, 'skipped': skipped}
    if check.summary == 's4':
        data = json.loads((folder / 'summary.json').read_bytes())
        qa.require(data['status'] == 'PASS' and not data['errors'], 'Failed S4 comparison')
        counts = data['coverage']
        for actual, expected in [('frames_matched', 'reference_frames'), ('compared_ranges', 'measurement_rows'),
                                 ('closure_fixes', 'exported_fixes'), ('compared_used', 'used_rows')]:
            qa.require(counts[actual] == counts[expected] > 0, f'Incomplete S4 comparison: {actual}')
        return {k: counts[k] for k in ('frames_matched', 'compared_ranges', 'closure_fixes')}
    if check.summary == 'long':
        runs = json.loads((folder / 'report.json').read_bytes())
        formats = {'json-full', 'json', 'svg', 'pdf', 'png', 'document', 'stream', 'html'}
        qa.require(isinstance(runs, dict) and set(runs) == {'1800', '7200'}, 'Missing export run')
        for run in runs.values():
            qa.require(set(run) == formats and all(run[fmt]['bytes'] > 0 for fmt in formats), 'Incomplete export run')
        return
    if check.summary == 'stream':
        data = json.loads((folder / 'report.json').read_bytes())
        rows = data['runs']
        expected = {(dataset + '_stream', mode): 'reference' if mode == 'serial' else 'matches_serial'
                    for dataset in ('cttc', 'labsat4') for mode in ('serial', 'acq', 'track', 'both')}
        actual = {(row['test'], row['mode']): row['equivalence'] for row in rows}
        qa.require(data['status'] == 'PASS_INITIAL' and len(rows) == len(expected) and actual == expected,
                   'Incomplete stream comparison')
        return {'runs': len(rows)}
    report = json.loads((log if check.summary == 'stdout' else folder / 'summary.json').read_bytes())
    qa.require(isinstance(report, dict), 'Expected a JSON object')
    passed = report.get('passed')
    qa.require((passed is True or (isinstance(passed, list) and passed)) and not report.get('error')
               and not report.get('failures'), 'Missing or failed check result')
    qa.require(report.get('complete', True) is True and not report.get('skipped'), 'Incomplete coverage in child report')
    if check.summary == 'stdout':
        negatives = report.get('negative_tests_rejected')
        qa.require(report.get('sigma_compared') is True and isinstance(negatives, list) and negatives,
                   'Incomplete L2C comparison or negative tests')
        counts = {k: report.get(k) for k in ('epochs', 'rows', 'exact_fields')}
        qa.require(all(type(v) is int and v > 0 for v in counts.values())
                   and report.get('comparisons') == counts['rows'] * counts['exact_fields'],
                   'Incomplete L2C comparison counts')
        return dict(counts, negative_tests=len(negatives))


def run_check(name, check, out, row):
    log = out / (name + '.log')
    env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(out / (name + '.sqlite3')),
               GNSSCOPE_QA_FIXTURES=str(qa.FIXTURES), PYTHONIOENCODING='utf-8')
    env.pop('GNSSCOPE_UPDATE_FAILED', None)
    if name in ('stream', 'cttc', 'rust-workspace'):
        env['GNSSCOPE_CTTC_IQ'] = str(check.files[0])
    if name == 'cttc':
        env['GNSSCOPE_STREAMING_TEST_MS'] = '100000'
    if name == 'stream':
        env['GNSSCOPE_LABSAT4_IQ'] = str(check.files[2])
    if name == 'labsat-2023':
        env['GNSSCOPE_LABSAT_2023_IQ'] = str(check.files[0].resolve())
    if name == 'l1-dynamic':
        env['GNSSCOPE_L1_DYNAMIC'] = str(check.files[0].parent)
    if name == 'ls4':
        env.update(GNSSCOPE_LS4_L1=str(check.files[0]), GNSSCOPE_LS4_DIR=str(check.files[3].parent))
    if name == 's1':
        env.update(PYTHON=sys.executable, S1_OUTPUT=str(out / name))
    started = time.monotonic()
    row.update(status='failed', log=log.name)
    try:
        row['executables'] = {str(p): qa.digest(p) for p in check.executables}
        with log.open('xb') as f:
            if name == 'l2c-core':
                with (out / 'epochs.csv').open('xb') as epochs:
                    proc = subprocess.run(check.command, cwd=qa.ROOT, stdout=epochs, stderr=f, env=env)
            else:
                proc = subprocess.run(check.command, cwd=qa.ROOT, stdout=f, stderr=subprocess.STDOUT, env=env)
        row['exit_code'] = proc.returncode
        qa.require(proc.returncode == 0, f'Exit {proc.returncode}, see {log.name}')
        counts = check_result(check, out / name, log)
        if counts:
            row['counts'] = counts
        qa.require(all(qa.digest(p) == row['executables'][str(p)] for p in check.executables), 'Executable changed')
        row['status'] = 'passed'
    except (OSError, ValueError, KeyError, TypeError) as error:
        row['details'] = [str(error)]
    finally:
        row['seconds'] = round(time.monotonic() - started, 3)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('checks', nargs='*', help='check or group names from --list (default: source)')
    parser.add_argument('--list', action='store_true', help='show checks, groups and underlying commands')
    parser.add_argument('--plan', action='store_true', help='only check prerequisites, without creating output')
    parser.add_argument('--fail-fast', action='store_true', help='stop after the first failed or unavailable check')
    parser.add_argument('--out', type=Path, help='fresh directory under target/qa (default: generated)')
    parser.add_argument('--binary', type=Path, default=BUILD / ('gnsscope' + EXE), help='executable for desktop checks')
    parser.add_argument('--expect-version', help='override manifest version for smoke, upgrade and exports')
    parser.add_argument('--event-replay-library', type=Path, help='native: also check the complete LabSat L1 LOSS fixture')
    parser.add_argument('--profile-library', type=Path, help='profile: copied replay/history.sqlite3 with LabSat L1 in run 2')
    parser.add_argument('--library', type=Path, default=qa.FOUR_RUN, help='workspace and exports: frozen four-run library')
    parser.add_argument('--l2c-library', type=Path, help='l2c-ui: runs.sqlite3 from l2c')
    parser.add_argument('--l2c-core', type=Path, default=BUILD / 'examples' / ('l2c_pvt' + EXE),
                        help='l2c-full or l2c-core: matching gnss-core example executable')
    parser.add_argument('--s4-reference', type=Path, default=qa.LEGACY / 'round4/reference',
                        help='s4: independent LabSat 4 reference directory')
    for flag in ('desktop', 'epochs', 'obs'):
        parser.add_argument('--' + flag, type=Path, help='saved L2C ' + flag + ' CSV')
    parser.add_argument('--previous', type=Path, help='upgrade: previous executable, draft: optional 0.8.8 baseline')
    parser.add_argument('--upgrade-library', type=Path, help='upgrade: closed L5 fixture with sidecars')
    parser.add_argument('--healthy-iq', type=Path, help='l5-healthy or cnav-filters: synthetic Int8 L5 recording')
    parser.add_argument('--truth', type=Path, help='Check independent truth CSV, required for cnav-filters')
    parser.add_argument('--reference', type=Path, help='l5: also compare the G28 reference files')
    parser.add_argument('--component-results', type=Path, help='Prior core results for component-ui, b1i-fgi-ui or l1c-skydel-ui')
    parser.add_argument('--l5-replay', type=Path, default=BUILD / 'examples' / ('l5_replay' + EXE))
    args = parser.parse_args(argv)
    if not __debug__:
        parser.error('QA needs assertions. Disable -O and PYTHONOPTIMIZE.')
    for key, value in vars(args).items():
        if isinstance(value, Path) and key != 'out':
            setattr(args, key, value.absolute())
    preview = qa.QA_ROOT / 'RUN'
    checks = catalog(args, preview)
    if args.list:
        for key, group in GROUPS.items():
            print(f'{key:18} {" + ".join(group)}')
        for key, check in checks.items():
            label = (' '.join(check.command) if check.command[0] == 'cargo' else
                     check.command[1].name if key == 's1' else
                     'unittest discover' if key == 'python' else
                     check.command[0].name if key == 'l2c-core' else Path(check.command[2]).name)
            platform = ' (macOS)' if check.mac else ' (POSIX)' if key in ('s1', 'stream') else ''
            if key == 'windows-frame':
                platform = ' (Windows)'
            print(f'{key:18} {label}{platform}')
        return 0
    selected = list(dict.fromkeys(key for group in args.checks or ['source'] for key in GROUPS.get(group, (group,))))
    unknown = [key for key in selected if key not in checks]
    if unknown:
        parser.error('Unknown checks: ' + ', '.join(unknown) + '. Use --list.')
    for name in ('component-ui', 'b1i-fgi-ui', 'l1c-skydel-ui'):
        if name in selected and not args.component_results:
            required = checks[name].dependencies
            if not set(required).issubset(selected):
                parser.error('Supply --component-results or include ' + ' '.join(required) + ' with ' + name + '.')
            selected.remove(name)
            selected.append(name)
    if (args.truth or args.healthy_iq) and not {'l5-healthy', 'cnav-filters'}.intersection(selected):
        parser.error('--truth and --healthy-iq require l5-healthy or cnav-filters.')
    if args.reference and not set(selected).intersection(GROUPS['l5']):
        parser.error('--reference requires a sky L5 check. Use --s4-reference for s4.')
    if 'l2c-full' in args.checks:
        if any((args.l2c_library, args.desktop, args.epochs, args.obs)):
            parser.error('l2c-full generates its own inputs. Use l2c-ui or l2c-export for saved results.')
        if any(key in args.checks for key in GROUPS['l2c-full']):
            parser.error('Select l2c-full or its individual checks separately.')
    if 'l2c-core' in selected and (args.epochs or args.obs):
        parser.error('l2c-core generates fresh epochs and observations. Omit --epochs and --obs.')
    # A comparison can precede the selected producer on the command line.
    if 'l2c-core' in selected:
        for name in ('l2c-export', 's4'):
            if name in selected and selected.index(name) < selected.index('l2c-core'):
                selected.remove(name)
                selected.append(name)
    try:
        version, source = qa.resolve_version(args.expect_version)
        if args.plan and args.out and qa.qa_path(args.out).exists():
            parser.error(f'Output directory already exists: {args.out}')
        out = None if args.plan else qa.new_output(args.out)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    if out:
        print(out, flush=True)
        checks = catalog(args, out)
    results = {key: dict(status='not_run', details=['stopped before this check']) for key in selected}
    report = dict(passed=False, expected_version=version, version_source=source, results=results)
    try:
        for key, row in results.items():
            check = checks[key]
            blocked = [k for k in check.dependencies if results[k]['status'] not in ('passed', 'ready')]
            if blocked:
                status, details = 'not_run', ['requires', *blocked]
            else:
                planned = [p for p in check.files if p and preview in p.parents] if args.plan and check.dependencies else ()
                try:
                    if key == 'ls4':
                        check = packed_inputs(check)
                    status, details = prerequisites(key, check, planned)
                except (OSError, ValueError, RuntimeError) as error:
                    status, details = 'failed', [str(error)]
            row.update(status=status, details=details, command=[str(arg) for arg in check.command],
                       inputs=[str(p) for p in check.files if p is not None])
            if status == 'ready' and out:
                run_check(key, check, out, row)
            print(key, row['status'], *row['details'], flush=True)
            if args.fail_fast and row['status'] not in ('ready', 'passed'):
                for later in results.values():
                    if 'command' not in later:
                        later['details'] = ['--fail-fast', key]
                break
        statuses = {r['status'] for r in results.values()}
        report['passed'] = statuses == {'passed'}
        if 'failed' in statuses:
            return 1
        return 0 if report['passed'] or (args.plan and statuses == {'ready'}) else 2
    finally:
        if out:
            qa.save(out / 'summary.json', report)


if __name__ == '__main__':
    sys.exit(main())
