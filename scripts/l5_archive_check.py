"""Check the current archive implementation on macOS. Set L5_ARCHIVE_V01 for a recorded fixture."""
import argparse
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys

from qa_common import ROOT, digest, new_output, save

AREA = ROOT / 'target/rc080/r2-archive'
CORE = 'crates/gnss-core/'


def legacy_base():
    """Keep the original round-two baseline available to named historical runs."""
    base = AREA / 'base'
    if not base.exists():
        base.mkdir(parents=True)
        names = subprocess.check_output(['git', 'ls-files', '-co', '--exclude-standard', '-z'], cwd=ROOT)
        for name in names.decode().split('\0'):
            if name and (ROOT / name).is_file():
                (base / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, base / name)
        (AREA / 'base.json').write_text(json.dumps({str(p.relative_to(base)): digest(p)
                                                   for p in base.rglob('*') if p.is_file()}, indent=2))
    return base, json.loads((AREA / 'base.json').read_text())


def freeze(out, legacy):
    source = out / 'source'
    if legacy:
        base, original = legacy_base()
    else:
        # Use this checkout's sources and lockfile together, even when an old base is present.
        base = ROOT
        files = subprocess.check_output(['git', 'ls-files', '-co', '--exclude-standard', '-z', '--',
                                         'Cargo.toml', 'Cargo.lock', 'crates'], cwd=ROOT)
        original = {p: digest(ROOT / p) for p in files.decode().split('\0') if p and (ROOT / p).is_file()}
    owned = [CORE + 'src/l5/archive.rs', CORE + 'examples/l5_replay.rs',
             CORE + 'tests/l5_archive.rs', 'scripts/l5_archive_check.py', 'scripts/l5_archive_bench.py',
             'scripts/qa_common.py']
    hashes = {}
    for name in sorted(set(original) | set(owned)):
        src = (ROOT if name in owned else base) / name
        if name not in owned and digest(src) != original[name]:
            raise RuntimeError('base changed: ' + name)
        dst = source / name
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        dst.chmod(dst.stat().st_mode & ~0o222)
        hashes[name] = digest(dst)
    (out / 'source.json').write_text(json.dumps(hashes, indent=2))
    return source, hashes


def legacy_fixture(out):
    # Independent V01 encoder, including a short final epoch and nested JSON.
    root = out / 'generated-v01'
    step, end = 6_138_000, 1_840_250_880
    for directory in (root, root / 'epochs'):
        directory.mkdir()
        with (directory / 'records').open('xb') as data, (directory / 'offsets').open('xb') as index:
            for i in range(1, 301):
                t = min(i * step, end)
                payload = (f'{t},epoch,0,false\n' if directory == root else json.dumps({'sample': t})).encode()
                data.write(struct.pack('<QQ', t, len(payload)) + payload)
                if i % 15 == 0:
                    index.write(struct.pack('<Q', data.tell()))
            (directory / 'complete').write_bytes(struct.pack('<8sQQQ', b'GNSL5V01', step * 15, end, data.tell()))
    return root


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument('name', nargs='?', help='historical round-two run name, uses the frozen baseline')
    group.add_argument('--out', type=Path, help='new directory under target/qa for a current-source check')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('macOS time -l is required')
    if args.name is not None and not args.name.isalnum():
        parser.error('use a fresh alphanumeric run name')
    out = new_output(AREA / args.name, AREA) if args.name else new_output(args.out, prefix='archive-')
    print(out, flush=True)
    source, hashes = freeze(out, bool(args.name))
    (out / 'tmp').mkdir()
    supplied = os.environ.get('L5_ARCHIVE_V01')
    legacy = Path(supplied).resolve() if supplied else legacy_fixture(out)
    print('V01 input', legacy, flush=True)
    env = dict(os.environ, TMPDIR=str(out / 'tmp'), CARGO_TARGET_DIR=str(out / 'build'),
               GNSSCOPE_RUNE_LIBRARY=str(out / 'runs.sqlite3'), RUNE_OPEN_INACTIVE='1',
               L5_ARCHIVE_V01=str(legacy))
    flags = ['--release', '--locked', '--offline', '-p', 'gnss-core']
    tasks = {
        'fmt': ['rustfmt', '--edition', '2021', '--check', CORE + 'src/l5/archive.rs',
                CORE + 'examples/l5_replay.rs', CORE + 'tests/l5_archive.rs'],
        'lint': ['cargo', 'clippy', *flags, '--example', 'l5_replay', '--test', 'l5_archive', '--', '-D', 'warnings'],
        'test': ['cargo', 'test', *flags, '--test', 'l5_archive', '--', '--include-ignored'],
        'compat': ['cargo', 'test', *flags, '--test', 'l5_real', 'indexed_windows_and_incomplete_segments'],
        'build': ['cargo', 'build', *flags, '--example', 'l5_replay'],
    }
    skipped = []
    if not Path('/usr/bin/sandbox-exec').is_file():
        skipped.append('deny_hard_links')
        tasks['test'].extend(['--skip', 'deny_hard_links'])
        print('sandbox-exec unavailable, skipping hard link denial test')
    (out / 'commands.json').write_text(json.dumps(tasks, indent=2))
    failed = []
    for key, command in tasks.items():
        with (out / (key + '.log')).open('x') as log:
            result = subprocess.run(command, cwd=source, env=env, stdout=log, stderr=subprocess.STDOUT)
        print(key, result.returncode, flush=True)
        if result.returncode:
            failed.append(key)
    if failed:
        raise SystemExit('failed: ' + ', '.join(failed))
    if any(digest(source / p) != h for p, h in hashes.items()):
        raise RuntimeError('snapshot changed')
    binary = out / 'build/release/examples/l5_replay'
    (out / 'binary.sha256').write_text(digest(binary) + '\n')
    subprocess.run([sys.executable, '-B', 'scripts/l5_archive_bench.py', str(out)],
                   cwd=source, env=env, check=True)
    if any(digest(source / p) != h for p, h in hashes.items()):
        raise RuntimeError('snapshot changed during benchmark')
    save(out / 'summary.json', dict(passed=True, complete=not skipped, skipped=skipped, legacy_base=bool(args.name),
                                    generated_v01=not supplied, binary_sha256=digest(binary)))


if __name__ == '__main__':
    main()
