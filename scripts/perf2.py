"""PCPS only. Run `python3 -B scripts/perf2.py check` or replace check with formal."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess

from qa_common import LABSAT, LEGACY, ROOT, new_output

FROZEN = LEGACY / 'final/frozen'
OUT = ROOT / 'target/rc070/round2/perf2'
ACQ = Path('crates/gnss-core/src/acquisition')
TEST = Path('crates/gnss-core/tests/perf2.rs')
CARGO = ['cargo', 'test', '--offline', '--locked', '--release', '-p', 'gnss-core']


def digest(path, length=None):
    with path.open('rb') as source:
        if length is not None:
            data = source.read(length)
            if len(data) != length:
                raise ValueError('Short IQ window')
            return hashlib.sha256(data).hexdigest()
        sha = hashlib.sha256()
        for block in iter(lambda: source.read(1 << 20), b''):
            sha.update(block)
        return sha.hexdigest()


def build(folder, side, iq, check):
    work = folder / side
    shutil.copytree(FROZEN, work, symlinks=True)
    if side == 'candidate':
        shutil.copytree(ROOT / ACQ, work / ACQ, dirs_exist_ok=True)
    shutil.copyfile(ROOT / TEST, work / TEST)
    env = dict(os.environ, CARGO_TARGET_DIR=str(folder / ('build-' + side)),
               GNSSCOPE_LABSAT4_IQ=str(iq))
    env.pop('PERF2_METER', None)
    output = subprocess.check_output(CARGO + ['--test', 'perf2', '--no-run', '--message-format=json'],
                                     cwd=work, env=env, text=True)
    (folder / f'{side}-build.jsonl').write_text(output)
    artifacts = [json.loads(line) for line in output.splitlines()]
    for item in artifacts:
        if item.get('reason') == 'compiler-message':
            print(item['message']['rendered'])
    exe, = [a['executable'] for a in artifacts if a.get('executable') and a['target']['name'] == 'perf2']
    if check and side == 'candidate':
        with (folder / 'unit.log').open('w') as log:
            subprocess.run(CARGO + ['--lib', 'acquisition'], cwd=work, env=env, stdout=log, check=True)
            subprocess.run([exe, '--skip', 'perf2'], cwd=work, env=env, stdout=log, check=True)
    return exe, env


def run(folder, built, side, mode, scans, label):
    exe, env = built[side]
    stem = f'{label}-{side}'
    env = dict(env, PERF2_MODE=mode, PERF2_SCANS=str(scans), PERF2_DUMP=str(folder / (stem + '.bin')))
    if mode == 'stress' and side == 'candidate':
        env['PERF2_METER'] = '1'
    proc = subprocess.run([exe, '--ignored', '--exact', 'perf2', '--nocapture'], env=env,
                          cwd=folder / side, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    (folder / (stem + '.log')).write_text(proc.stdout)
    print(stem, proc.stdout, flush=True)
    proc.check_returncode()
    return proc.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=['check', 'quick', 'formal'])
    parser.add_argument('--scans', type=int, default=3, help='scans per warmed process (B1 default 3)')
    parser.add_argument('--out', type=Path, help='new directory under target/qa (default: generated)')
    args = parser.parse_args()
    if args.scans < 1:
        parser.error('scans must be positive')
    iq = Path(os.getenv('GNSSCOPE_LABSAT4_IQ', LABSAT / 'File_L1C(A).dat')).resolve(strict=True)
    if iq.stat().st_size != 1_121_845_248 * 2 or digest(iq, 409200) != '0b63a3b5b8678251c1afe03044721f8a8e9fb4230a4adb1b9de30b61facf411c':
        raise ValueError('Expected LabSat 4 L1 recording and verified 20 ms prefix')
    folder = new_output(args.out, OUT, prefix='perf2-' + args.mode + '-')
    print(folder, flush=True)
    info = dict(mode=args.mode, platform=platform.platform(), cpu=platform.processor(),
                rustc=subprocess.check_output(['rustc', '-Vv'], text=True), threads=4,
                iq=str(iq), iq_10ms_sha256=digest(iq, 204600), scans=args.scans, warmup=1,
                rustflags=os.getenv('RUSTFLAGS'), load=os.getloadavg(),
                sha256={os.path.relpath(f, ROOT): digest(f) for f in [ROOT / TEST, ROOT / 'Cargo.lock',
                        *sorted((ROOT / ACQ).rglob('*.rs')), *sorted((FROZEN / ACQ).rglob('*.rs'))]})
    (folder / 'environment.json').write_text(json.dumps(info, indent=2))
    sides = ['base', 'candidate']
    built = {s: build(folder, s, iq, args.mode == 'check') for s in sides}
    if args.mode == 'check':
        hashes = {}
        for mode in ['stress', 'compare']:
            for side in sides:
                run(folder, built, side, mode, 1, mode)
            files = [folder / f'{mode}-{side}.bin' for side in sides]
            subprocess.run(['cmp', *files], check=True)
            hashes[mode] = digest(files[0])
        print(hashes)
        (folder / 'equal.json').write_text(json.dumps(hashes, indent=2))
        return

    samples = {s: [] for s in sides}
    reference = None
    for pair in range(5 if args.mode == 'formal' else 2):
        for side in (sides if pair % 2 == 0 else reversed(sides)):
            log = run(folder, built, side, 'time', args.scans, str(pair + 1))
            result, = [line for line in log.splitlines() if line.startswith('PERF2 results=')]
            if reference is not None and result != reference:
                raise ValueError('Acquisition results differ')
            reference = result
            samples[side].append(int(log.split('PERF2 ns=')[1].splitlines()[0]) / args.scans / 1e6)
    med = {s: statistics.median(v) for s, v in samples.items()}
    gain = 100 * (1 - med['candidate'] / med['base'])
    summary = dict(mode=args.mode, ms_per_scan=samples, median_ms=med, reduction_pct=gain,
                   range_ms={s: [min(v), max(v)] for s, v in samples.items()}, load_end=os.getloadavg())
    print(folder, summary)
    (folder / 'summary.json').write_text(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
