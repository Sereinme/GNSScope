"""Resolve the pinned PocketSDR source. Only the explicit CLI flag permits a fetch."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess

DEFAULT = Path('target/rc070/signals/pocket.py')
COMMIT = '696404b6712cb8e7e9bb85b6b14e089bbc90e88e'
URL = f'https://raw.githubusercontent.com/tomojitakasu/PocketSDR/{COMMIT}/python/sdr_code.py'
SHA256 = '5d7ebdb0fd2877def070521d5ef8d6eeb236cee6ee4324b5d6cbc59a73aa6200'


def read_reference(fetch=False):
    local = DEFAULT if fetch else Path(os.environ.get('GNSSCOPE_QA_FIXTURES', '.')) / DEFAULT
    path = Path(os.environ.get('S1_REFERENCE', local))
    download = not path.exists() and not path.is_symlink()
    if download:
        if not fetch or path != DEFAULT:
            raise FileNotFoundError(f'{path} missing. Use --reference PATH or --fetch-reference')
        source = subprocess.check_output(['curl', '-q', '-fsS', '--max-time', '60', URL])
    else:
        source = path.read_bytes()
    if hashlib.sha256(source).hexdigest() != SHA256:
        raise ValueError(f'{path} PocketSDR SHA-256 mismatch. Expected {SHA256}. No overwrite.')
    if download:
        with path.open('xb') as f:
            f.write(source)
    return source


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--fetch-reference', action='store_true')
    args = parser.parse_args()
    try:
        read_reference(args.fetch_reference)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f'S1 FAIL: {exc}') from exc
