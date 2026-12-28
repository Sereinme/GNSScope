"""Private Windows runner experiment on GNSScope's own unsigned development build."""
import ctypes, hashlib, importlib, json, os, shutil, sqlite3, struct, subprocess as sp, sys, zipfile
from contextlib import closing
from pathlib import Path

assert os.environ['GNSSCOPE_TEST_HOST']=='github-hosted' and os.environ['GITHUB_REF']=='refs/heads/qa/089-windows-stack'
tmp=Path(os.environ['RUNNER_TEMP'])
root=tmp/'stack-check'
root.mkdir()
editbin=Path(sys.argv[1]).resolve(strict=True)
archive=tmp/'candidate/GNSScope-v0.8.9-windows-x86_64-portable.zip'
def sha(b):return hashlib.sha256(b).hexdigest()
assert sha(archive.read_bytes())=='13e0473b7c044d75ca0fbe19eef670646ea10eee2bb9e60fc4ed514955581323'
with zipfile.ZipFile(archive) as z:source=z.read('GNSScope.exe')
assert sha(source)=='5b24d21a1b1aa789531b82505f3fbb6493bbfe17a08a2ad2799e51acf68d02d3'
base=struct.unpack_from('<I',source,60)[0]+24
assert struct.unpack_from('<H',source,base)[0]==0x20b
assert struct.unpack_from('<QQ',source,base+72)==(8388608,4096)
seed=tmp/'upgrade-windows'
library=Path('验收 space/观测 library.sqlite3')
wal=Path(str(seed/library)+'-wal')
assert not wal.exists() or not wal.stat().st_size
dbhash=sha((seed/library).read_bytes())
evidence=json.loads((seed/library.parent/'pre-upgrade.json').read_bytes())
assert evidence['prn']=='G16' and evidence['cursor']=='T + 4.100 s'
log=(root/'measurements.jsonl').open('x')
def record(**kwargs):
    line=json.dumps(kwargs,sort_keys=True)
    print(line,file=log,flush=True)
    print(line,flush=True)
record(source=sha(source),database=dbhash,expected=evidence)
for size in (1,8,2,4,1,8):
    trial=sum(1 for d in root.glob(f'{size}m-*'))+1
    d=root/f'{size}m-{trial}'
    shutil.copytree(seed,d)
    assert sha((d/library).read_bytes())==dbhash
    exe=d/'GNSScope.exe'
    exe.write_bytes(source)
    if size!=8:
        sp.run([editbin,'/NOLOGO',f'/STACK:{size<<20}',exe],check=True)
    binary=exe.read_bytes()
    reserve,commit=struct.unpack_from('<QQ',binary,base+72)
    assert (reserve,commit)==(size<<20,4096)
    # Optional-header checksum and stack reserve are the only expected changes.
    assert source[:base+64]==binary[:base+64] and source[base+68:base+72]==binary[base+68:base+72]
    assert source[base+80:]==binary[base+80:]
    if size==8:assert source==binary
    p=sp.run([sys.executable,'-X','utf8','-B','scripts/check-release-smoke.py','--binary',exe,
              '--upgrade-stage','verify','--output-dir',d],stdout=sp.PIPE,stderr=sp.STDOUT,timeout=200)
    (d/'verify.log').write_bytes(p.stdout)
    app=(d/library.parent/'upgraded.log').read_bytes()
    overflow=b'upgraded exited 3221225725' in p.stdout and b'has overflowed its stack' in app and b"thread 'main'" in app
    passed=p.returncode==0 and b'Upgrade and restart passed on v0.8.9' in p.stdout
    record(size=size,trial=trial,exe=sha(binary),reserve=reserve,commit=commit,passed=passed,
           overflow=overflow,verifier=p.returncode,stdout=p.stdout.decode('utf-8','replace')[-650:])
    assert passed or overflow
    if size==8:assert passed
frame=importlib.import_module('check-windows-frame')
frame.user,frame.gdi=ctypes.windll.user32,ctypes.windll.gdi32
for size in (1,8):
    d=root/f'desktop-{size}m'
    shutil.copytree(seed,d)
    assert sha((d/library).read_bytes())==dbhash
    exe=root/f'{size}m-1/GNSScope.exe'
    env=dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(d/library),GNSSCOPE_SPLASH='0')
    try:
        result=frame.live_windows(exe,d,env,'captured')
    except RuntimeError as error:
        output=(d/'window-captured.log').read_bytes()
        record(desktop=size,passed=False,error=str(error),stderr=output.decode(errors='replace')[-800:])
        assert size==1 and b'has overflowed its stack' in output and '3221225725' in str(error)
        continue
    assert result['accessibility']['settings-general']=='常规'
    with closing(sqlite3.connect((d/library).as_uri()+'?mode=ro',uri=True)) as conn:
        assert conn.execute('PRAGMA integrity_check').fetchone()==('ok',)
        archive=conn.execute('SELECT id, source, outcome, settings, snapshot FROM analysis_runs').fetchall()
        assert sha(json.dumps(archive).encode())==evidence['run']
        assert not conn.execute("SELECT * FROM workbench_preferences WHERE name='pending'").fetchall()
    record(desktop=size,passed=True,windows=result,run=evidence['run'])
assert sha((seed/library).read_bytes())==dbhash
record(complete=True,database=dbhash)
