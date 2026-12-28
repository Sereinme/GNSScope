"""Unpack only the verified candidate from this repository on a disposable runner."""
import hashlib
import io
import os
from pathlib import Path
import subprocess
import sys
import zipfile

assert os.environ['GITHUB_REF'] == 'refs/heads/qa/089-win32-picker'
root = Path(os.environ['RUNNER_TEMP'])
item = 'repos/Sereinme/GNSScope/actions/artifacts/18029091784/zip'
data = subprocess.check_output(['gh', 'api', item])
assert hashlib.sha256(data).hexdigest() == 'd2f97532e405d5d43d959b8f14903844d69671fe7ec0b494f88d2c1658a9dd7c'
target = root/sys.argv[1]
assert not target.exists()
with zipfile.ZipFile(io.BytesIO(data)) as z:
    assert z.testzip() is None
    if sys.argv[1] == 'portable':
        with zipfile.ZipFile(io.BytesIO(z.read('GNSScope-v0.8.9-windows-x86_64-portable.zip'))) as payload:
            payload.extractall(target)
    else:
        assert sys.argv[1] == 'installed'
        setup = Path(z.extract('GNSScope-v0.8.9-windows-x86_64-setup.exe', root))
        subprocess.run([setup, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', f'/DIR={target}'], check=True, timeout=90)
exe = target/'GNSScope.exe'
assert hashlib.sha256(exe.read_bytes()).hexdigest() == '2a3faee3606e234ad19d6e7c8b73914e047c6b882e762851b5fd22f5836a7114'
print('Verified the candidate archive, package and executable', sys.argv[1])
