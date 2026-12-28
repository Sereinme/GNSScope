import csv,hashlib,importlib,json,os,plistlib,shutil,sqlite3,subprocess as sp,threading
from pathlib import Path

assert os.environ['GITHUB_REF']=='refs/heads/qa/089-macos-picker' and os.environ['GNSSCOPE_TEST_HOST']=='github-hosted'
out=Path.cwd()/'mac-probe'
destination=out/'导出 目录'
destination.mkdir()
exe=out/'GNSScope.app/Contents/MacOS/GNSScope'
db=out/'isolated.sqlite3'
data=Path.cwd()/'data/qa/089/文件 测试'
data.mkdir(parents=True)
trace=(out/'actions.jsonl').open('x',encoding='utf-8')
smoke=importlib.import_module('check-release-smoke')

def log(event,**kw):
    print(json.dumps(dict(event=event,**kw),ensure_ascii=False),file=trace,flush=True)
    print(event,kw,flush=True)

def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()

def library():
    conn=sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)
    try:
        assert conn.execute('pragma integrity_check').fetchall()==[('ok',)]
        assert not conn.execute("select * from workbench_preferences where name='pending'").fetchall()
        row,=conn.execute('select * from analysis_runs').fetchall()
        return hashlib.sha256(repr(row).encode()).hexdigest()
    finally:conn.close()

for name,rate,center,size in [('实测界面 L2C',10230000,1227600000,818400),('文件 L5',30690000,1176450000,2455200),('奇数 L2C',10230000,1227600000,818399)]:
    (data/(name+'.dat')).write_bytes(bytes(size))
    (data/(name+'.ini')).write_bytes(f'''#LS4 config file
[config]
OP_MODE=LS4
CHN=1
QUA=8
QUAN_A=8
SFT=16
SMP={rate}
SMP_OFFSET=0
BW_DIV_A=1
[channel A]
CFA={center}
BUF_SIZE_A=64
[channel B]
BUF_SIZE_B=0
[channel C]
BUF_SIZE_C=0
'''.replace('\n','\r\n').encode())
inputs={f.name:digest(f) for f in data.iterdir()}
log('inputs',generated=inputs)
ready=dict(type='mark',name='run-ready',key='timeline-annotations',wait_s=25)
ref=out/'reference.csv'
for name,events in [('seed',[smoke.tap('configuration-tab'),smoke.tap('demo-observations'),ready]),
                    ('reference',[ready,smoke.shortcut('e'),dict(type='file-dialog',path=str(ref))])]:
    script=out/(name+'.json')
    script.write_text(json.dumps([dict(e,t=.25+.75*i) for i,e in enumerate(events)]))
    sp.run([exe,'--size','1568x900','--scale','1','--fps','4','--settle','--at','3.25','--script',script,
            '--tree',out/(name+'.tree.json'),'--snap',out/(name+'.png')],cwd=out,check=True,timeout=120,
           env=dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(db)))
    if name=='seed':before=library()
rows=list(csv.DictReader(ref.open(newline='')))
assert len(rows)==960 and library()==before and {row['source'] for row in rows}=={'simulated'}
log('seed',binary=digest(exe),archive=before,csv=digest(ref),rows=len(rows))
helper=out/'FileSource.app'
contents=helper/'Contents'
(contents/'MacOS').mkdir(parents=True)
(contents/'Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='FileSource',CFBundleName='FileSource',
        CFBundleIdentifier='org.gnsscope.probe.filesource',CFBundlePackageType='APPL',CFBundleVersion='1')))
sp.run(['xcrun','swiftc','-swift-version','5','scripts/FileSource.swift','-o',contents/'MacOS/FileSource'],check=True)
sp.run(['codesign','-s','-','--force',helper],check=True)
(out/'hosted').write_text(os.environ['GITHUB_RUN_ID'])
bundle=out/'probe.xcresult'
done=False
try:
    modes=[]
    original=destination.stat().st_mode & 0o777
    with (out/'xcode.log').open('xb') as stream:
        result=sp.Popen(['xcodebuild','test','-project','Dialogs.xcodeproj','-scheme','Panels','-destination','platform=macOS',
                        '-parallel-testing-enabled','NO','-derivedDataPath',os.environ['RUNNER_TEMP']+'/derived','-resultBundlePath',bundle],
                        stdout=sp.PIPE,stderr=sp.STDOUT,env=dict(os.environ,NSUnbufferedIO='YES'))
        deadline=threading.Timer(520,result.kill)
        deadline.start()
        try:
            for line in result.stdout:
                stream.write(line)
                if line.strip() not in (b'FIXTURE-MODE-365',b'FIXTURE-MODE-493'):continue
                assert not destination.is_symlink() and destination.is_dir() and not list(destination.iterdir())
                assert library()==before and not (out/'观测 数据.csv').exists()
                mode=int(line.strip().rsplit(b'-',1)[1]);modes.append(mode)
                assert modes==[0o555,0o755][:len(modes)]
                destination.chmod(mode)
                assert os.access(destination,os.W_OK)==(mode==0o755)
                log('mode',permissions=oct(mode),empty=True,archive=before)
            result.wait(timeout=10)
        finally:
            deadline.cancel()
            if result.poll() is None:result.kill();result.wait()
            if not destination.is_symlink():destination.chmod(original)
    print((out/'xcode.log').read_text(errors='replace')[-4500:])
    assert result.returncode==0 and modes==[0o555,0o755]
    done='PASS-NSOPENPANEL-AND-QUIT' in (out/'xcode.log').read_text(errors='replace')
    assert done and 'PASS-NSSAVEPANEL' in (out/'xcode.log').read_text()
    export,=destination.iterdir()
    assert export.name=='观测 数据.csv' and export.read_bytes()==ref.read_bytes()
    refusal,=[s for s in (out/'xcode.log').read_text().splitlines() if s in ('REFUSED-BY-WORKBENCH','REFUSED-BY-PANEL')]
    log('saved',file=export.name,csv=digest(export),bytes=export.stat().st_size,refusal=refusal)
    export.rename(out/export.name)
finally:
    assert inputs=={f.name:digest(f) for f in data.iterdir()} and library()==before
    if bundle.exists():
        attachments=out/'attachments'
        sp.run(['xcrun','xcresulttool','export','attachments','--path',bundle,'--output-path',attachments],check=True)
        manifest=attachments/'manifest.json'
        if manifest.is_file():
            shutil.copyfile(manifest,out/'attachments.txt')
            for test in json.loads(manifest.read_text()):
                for a in test.get('attachments',[]):
                    name=Path(a['suggestedHumanReadableName']).name
                    src=attachments/Path(a['exportedFileName']).name
                    if src.is_file() and name.endswith(('.txt','.png','.jpeg','.jpg')):
                        shutil.copyfile(src,out/name)
    log('integrity',archive=before,unchanged=len(inputs),queue=0,exit=0 if done else None)
