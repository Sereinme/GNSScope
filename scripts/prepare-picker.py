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
item = 'repos/Sereinme/GNSScope/actions/artifacts/18037551377/zip'
data = subprocess.check_output(['gh', 'api', item])
assert hashlib.sha256(data).hexdigest() == '779102f1905f50b22cccf613716abf3930dced5a749b8a0b31e4aba815176589'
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
assert hashlib.sha256(exe.read_bytes()).hexdigest() == '5b24d21a1b1aa789531b82505f3fbb6493bbfe17a08a2ad2799e51acf68d02d3'
print('Verified the candidate archive, package and executable', sys.argv[1])
