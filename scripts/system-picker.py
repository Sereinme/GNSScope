"""Manual #86 diagnostic on an isolated GitHub-hosted desktop. No client hooks."""
import csv
import ctypes as c
from ctypes import wintypes as w
import errno
import hashlib
import importlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

assert os.environ['GITHUB_REF'] == 'refs/heads/qa/089-win32-picker'
assert os.environ['GITHUB_ACTIONS'] == 'true' and os.environ['GNSSCOPE_TEST_HOST'] == 'github-hosted'
frame = importlib.import_module('check-windows-frame')
smoke = importlib.import_module('check-release-smoke')
user = frame.user = c.windll.user32
user.SetThreadDpiAwarenessContext(c.c_void_p(-4))
user.GetForegroundWindow.restype = user.WindowFromPoint.restype = w.HWND
user.WindowFromPoint.argtypes = [w.POINT]
temp = Path(os.environ['RUNNER_TEMP'])
root = temp/'picker'
root.mkdir()
exe = temp/sys.argv[1]/'GNSScope.exe'
assert frame.digest(exe) == '5b24d21a1b1aa789531b82505f3fbb6493bbfe17a08a2ad2799e51acf68d02d3'
data = Path.cwd()/'data/qa/089/文件 测试'
data.mkdir(parents=True)
db = root/'isolated.sqlite3'
env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db), GNSSCOPE_SPLASH='0')
trace = (root/'actions.jsonl').open('x',encoding='utf-8')


def log(event, **kw):
    print(json.dumps(dict(event=event, **kw),ensure_ascii=False),file=trace,flush=True)
    print(event, str(kw)[:700], flush=True)


def library():
    conn = sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)
    try:
        assert conn.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert not conn.execute("SELECT * FROM workbench_preferences WHERE name='pending'").fetchall()
        record, = conn.execute('SELECT * FROM analysis_runs').fetchall()
        return hashlib.sha256(repr(record).encode()).hexdigest()
    finally:
        conn.close()


def setup():
    # Seed one completed run and an independent reference export before the live session.
    ready = dict(type='mark',name='run-ready',key='timeline-annotations',wait_s=25)
    reference = root/'reference.csv'
    for name,events in [('prepare',[smoke.tap('configuration-tab'),smoke.tap('demo-observations'),ready]),
                        ('baseline',[ready,smoke.shortcut('e'),dict(type='file-dialog',path=str(reference))])]:
        script = root/(name+'.json')
        script.write_text(json.dumps([dict(e,t=.25+.75*i)for i,e in enumerate(events)]), encoding='utf-8')
        subprocess.run([exe,'--size','1568x900','--scale','1','--fps','4','--settle','--at','3.25',
                        '--script',script,'--tree',root/(name+'.tree.json'),'--snap',root/(name+'.png')],
                       cwd=root,env=env,timeout=120,check=True)
        if name == 'prepare':
            before = library()
    assert library()==before
    with reference.open(encoding='utf-8',newline='') as f:
        rows = list(csv.DictReader(f))
    assert {r['source'] for r in rows}=={'simulated'} and any(r['prn']=='G16' and r['elapsed_ms']=='4100' and r['channel']=='Locked' for r in rows)
    log('seed',binary=frame.digest(exe),archive=before,rows=len(rows),csv=frame.digest(reference))
    return before


def fixture(name, rate, center, size):
    path = data/name
    path.write_bytes(bytes(size))
    ini = f'''#LS4 config file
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
'''
    path.with_suffix('.ini').write_text(ini,encoding='ascii')
    return path


class Keyboard(c.Structure):
    _fields_ = [('vk', w.WORD),('scan', w.WORD),('flags', w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]


class Mouse(c.Structure):
    _fields_ = [('x',w.LONG),('y',w.LONG),('data',w.DWORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]


class Payload(c.Union):
    _fields_ = [('key',Keyboard),('mouse',Mouse)]


class Input(c.Structure):
    _fields_ = [('kind',w.DWORD),('payload',Payload)]


class ThreadInfo(c.Structure):
    _fields_ = [('size',w.DWORD),('flags',w.DWORD),('active',w.HWND),('focus',w.HWND),
                ('capture',w.HWND),('menu',w.HWND),('move',w.HWND),('caret',w.HWND),('rect',w.RECT)]


def owned(hwnd):
    pid = w.DWORD()
    tid = user.GetWindowThreadProcessId(hwnd,c.byref(pid))
    return tid if tid and pid.value==app.pid and app.poll() is None else None


def describe(hwnd):
    text,kind = c.create_unicode_buffer(256),c.create_unicode_buffer(256)
    user.GetWindowTextW(hwnd,text,len(text))
    user.GetClassNameW(hwnd,kind,len(kind))
    return text.value,kind.value


def active():
    hwnd = w.HWND(user.GetForegroundWindow())
    if hwnd.value and owned(hwnd) and user.IsWindowVisible(hwnd):
        return hwnd


def await_window(test, description):
    def check():
        hwnd = active()
        if hwnd and test(hwnd):
            return hwnd
    return frame.wait_for(app,check,description)


def send(hwnd, events):
    assert owned(hwnd) and user.GetForegroundWindow() == hwnd.value
    count = len(events)
    assert user.SendInput(count,(Input*count)(*events),c.sizeof(Input)) == count


def keys(hwnd,*codes):
    send(hwnd,[Input(1,Payload(key=Keyboard(vk=v, flags=flag)))
               for flag, seq in [(0,codes),(2,reversed(codes))] for v in seq])


def click(item):
    assert item['enabled'] and item['role'] in ('ControlType.Button','ControlType.TabItem')
    point = w.POINT(*item['center'])
    assert user.WindowFromPoint(point)==hwnd.value and user.SetCursorPos(point.x,point.y)
    time.sleep(.1)
    assert user.WindowFromPoint(point)==hwnd.value
    send(hwnd,[Input(0,Payload(mouse=Mouse(flags=i))) for i in [2,4]])
    log('click',key=item['key'],xy=item['center'])


def observe(stage, predicate):
    end = time.monotonic()+18
    last = None
    while True:
        assert app.poll() is None
        reader.stdin.write('tree\n')
        reader.stdin.flush()
        line = reader.stdout.readline()
        assert line, 'UIA reader stopped'
        items = json.loads(line)
        keyed = {r['key']:r for r in items if r['key']}
        names = {r['name'] for r in items}
        focus = [r['key'] for r in items if r['focused']]
        matched = predicate(keyed,names)
        current = [r for r in items if r['role']!='ControlType.ToolTip']
        ok = matched and current==last
        last = current if matched else None
        if ok or time.monotonic() > end:
            log('tree',stage=stage,matched=bool(ok),focused=focus,items=items)
            assert ok, (stage, sorted(keyed), sorted(n for n in names if n)[:65])
            return keyed
        time.sleep(.2)


def modal(title,path=None,deny=False):
    panel = await_window(lambda h: h.value!=hwnd.value and describe(h)==(title,'#32770'),title)
    log('dialog',title=title,name=path.name if path else None,winclass=describe(panel)[1])
    if path is None:
        keys(panel,27)
    else:
        def editor():
            info = ThreadInfo(size=c.sizeof(ThreadInfo))
            if user.GetGUIThreadInfo(owned(panel),c.byref(info)) and info.focus:
                field = w.HWND(info.focus)
                if owned(field) and user.IsChild(panel,field) and describe(field)[1]=='Edit':
                    return field
        def text(field):
            buf = c.create_unicode_buffer(512)
            frame.message(field,0x000D,len(buf),c.addressof(buf))
            return buf.value
        field = frame.wait_for(app,editor,'focus filename edit')
        if path.suffix=='.csv':
            frame.wait_for(app,lambda:text(field).startswith('GNSScope-simulated'),'load suggested name')
        time.sleep(.5)
        assert editor().value==field.value
        log('editor',suggested=text(field))
        keys(panel,17,ord('A'))
        send(panel,[Input(1,Payload(key=Keyboard(scan=ord(ch),flags=flag))) for ch in str(path) for flag in (4,6)])
        frame.wait_for(app,lambda:text(field)==str(path),'type filename')
        time.sleep(.4)
        log('typed',matches=text(field)==str(path),name=Path(text(field)).name)
        assert editor().value==field.value and text(field)==str(path)
        keys(panel,13)
    refused=False
    if deny:
        reply=await_window(lambda h:h.value!=panel.value and (h.value==hwnd.value or describe(h)[1]=='#32770'),'validation of unwritable directory')
        if reply.value!=hwnd.value:
            assert owned(reply) and user.IsWindow(panel)
            time.sleep(.35)
            reader.stdin.write(str(reply.value)+'\n')
            reader.stdin.flush()
            items=json.loads(reader.stdout.readline())
            labels=[v['name'] for v in items if v['name']]
            log('native-refusal',title=describe(reply),labels=labels)
            assert any(word in ' '.join(labels).lower() for word in ('permission','access','denied','write','administrator','privilege'))
            assert 'Documents folder' in ' '.join(labels) and {'Yes','No'} <= set(labels)
            def enabled_no():
                assert user.GetForegroundWindow()==reply.value and owned(reply)
                reader.stdin.write(str(reply.value)+'\n')
                reader.stdin.flush()
                controls=json.loads(reader.stdout.readline())
                choices=[i for i in controls if i['name']=='No' and i['enabled']]
                return choices[0] if len(choices)==1 else None
            log('choices',items=[i for i in items if i['name'] in ('Yes','No')])
            no=frame.wait_for(app,enabled_no,'enabled No option')
            log('enabled-no',item=no)
            keys(reply,18,ord('N'))
            dest=await_window(lambda h:h.value in (hwnd.value,panel.value) and user.IsWindowEnabled(h),'dismiss refusal')
            log('declined',button=no['name'],returned=describe(dest))
            if dest.value==panel.value:
                keys(panel,27)
            refused=True
    def focused(h):
        if h.value!=hwnd.value or user.IsWindow(panel) or not user.IsWindowEnabled(h):return False
        info=ThreadInfo(size=c.sizeof(ThreadInfo))
        return (user.GetGUIThreadInfo(owned(h),c.byref(info)) and info.focus==hwnd.value and
                not any(user.GetAsyncKeyState(k)&0x8000 for k in (13,17,27)))
    await_window(focused,'restore workbench focus')
    log('returned',title=title,accepted=bool(path) and not refused,focused=True)
    return refused


def drag(paths):
    assert all(p.parent==data and p.is_file() for p in paths)
    src=subprocess.Popen(['powershell.exe','-NoProfile','-NonInteractive','-Sta','-File',
                          Path(__file__).with_name('picker-source.ps1'),*paths],stdout=subprocess.PIPE,encoding='ascii')
    try:
        source=w.HWND(int(src.stdout.readline()))
        pid=w.DWORD()
        user.GetWindowThreadProcessId(source,c.byref(pid))
        assert pid.value==src.pid
        start=w.POINT(60,24)
        end=w.POINT(420,250)
        assert user.ClientToScreen(source,c.byref(start)) and user.ClientToScreen(hwnd,c.byref(end))
        assert user.WindowFromPoint(start)==source.value and user.WindowFromPoint(end)==hwnd.value and owned(hwnd)
        assert user.SetCursorPos(start.x,start.y)
        time.sleep(.2)
        def button(flags):
            packet=Input(0,Payload(mouse=Mouse(flags=flags)))
            assert user.SendInput(1,c.byref(packet),c.sizeof(Input))==1
        assert user.WindowFromPoint(start)==source.value
        button(2)
        try:
            time.sleep(.25)
            for i in range(1,26):
                assert user.SetCursorPos(start.x+(end.x-start.x)*i//25,start.y+(end.y-start.y)*i//25)
                time.sleep(.035)
            time.sleep(.3)
            assert user.WindowFromPoint(end)==hwnd.value and owned(hwnd)
        finally:
            button(4)
        reply=src.communicate(timeout=10)[0].strip()
        log('drag',files=[p.name for p in paths],result=reply)
        assert src.returncode==0 and reply=='Copy'
    finally:
        if src.poll() is None:
            src.kill()
            src.wait()


def run():
    picker = 'Choose IQ or real recording'
    export = 'Export visible run observations'
    tabs=['view-'+name for name in ('overview','iq','acquisition','tracking','navigation','observations','position','compare')]
    def selected(s,key):
        return all(t in s and s[t]['role']=='ControlType.TabItem' and s[t].get('selected')==(key==t) for t in tabs)
    current=observe('replay',lambda s,n: 'commands' in s and 'timeline-annotations' in s and selected(s,'view-overview'))
    for key in ('view-tracking','view-overview'):
        click(current[key])
        current=observe(key,lambda s,n: 'T + 4.000 s' in n and selected(s,key))
    keys(hwnd,17,ord('O'))
    modal(picker)
    observe('replay-cancel',lambda s,n: 'timeline-annotations' in s and 'clear-draft' not in s)
    keys(hwnd,17,ord('E'))
    modal(export)
    observe('save-cancel',lambda s,n:'timeline-annotations' in s and 'T + 4.000 s' in n)
    assert list(root.glob('*.csv')) == [root/'reference.csv']
    directory=root/'只读 目录'
    directory.mkdir()
    out = directory/'观测 数据.csv'
    who=subprocess.check_output(['whoami.exe'],text=True).strip()
    assert who and directory.parent==root and not list(directory.iterdir())
    subprocess.run(['icacls.exe',directory,'/deny',who+':(WD)'],check=True)
    try:
        try:
            with (directory/'cannot-create').open('xb'):pass
        except PermissionError as exc:
            assert exc.errno==errno.EACCES
            log('blocked-directory',errno=exc.errno,winerror=exc.winerror)
        else:
            raise AssertionError('write protection is ineffective')
        keys(hwnd,17,ord('E'))
        refused=modal(export,out,True)
        if refused:
            observe('blocked-in-dialog',lambda s,n:'timeline-annotations' in s and 'T + 4.000 s' in n and 'notice' not in s)
        else:
            observe('blocked-in-app',lambda s,n:'T + 4.000 s' in n and 'notice' in s and 'Could not save CSV' in s['notice']['name'] and 'os error 5' in s['notice']['name'])
        assert not list(directory.iterdir()) and library()==baseline
    finally:
        subprocess.run(['icacls.exe',directory,'/remove:d',who],check=True)
    keys(hwnd,17,ord('E'))
    modal(export,out)
    frame.wait_for(app,lambda: out.exists() and out.read_bytes()==(root/'reference.csv').read_bytes(),'export identical CSV')
    observe('saved',lambda s,n:'T + 4.000 s' in n and 'notice' in s and 'CSV saved' in s['notice']['name'] and out.name in s['notice']['name'])
    log('saved',file=out.name,bytes=out.stat().st_size,csv=frame.digest(out),recovered=True)
    out.rename(root/out.name)
    keys(hwnd,17,ord('N'))
    def empty(s,n):
        return 'open-iq' in s and 'clear-draft' not in s and 'start-analysis' in s and not s['start-analysis']['enabled']
    state = observe('blank',empty)
    click(state['open-iq'])
    modal(picker)
    state = observe('blank-cancel',empty)
    def select(label,path,band=None,error=None):
        nonlocal state
        click(state['open-iq'])
        modal(picker,path)
        def check(s,names):
            if not (path.name in names and {'open-iq','clear-draft','start-analysis'} <= s.keys()):
                return False
            if error:
                return not s['start-analysis']['enabled'] and 'draft-error' in s and error in s['draft-error']['name']
            return (s['start-analysis']['enabled'] and 'signal-readout' in s and not {'signal-selector','draft-error'} & s.keys() and
                    not s['signal-readout']['focusable'] and 'INI' in s['signal-readout']['name'] and
                    (band!='GPS-L5' or ('l5-policy-value' in s and s['l5-policy-value']['name']=='Strict')) and
                    band in names and 'LabSat 4 INI' in names and ('l2c-cm-diagnostic' in s)==(band=='GPS-L2C'))
        state = observe(label,check)
        assert state['open-iq']['enabled'] and state['clear-draft']['enabled']
    select('first',l2,'GPS-L2C')
    keys(hwnd,17,ord('O'))
    modal(picker)
    state = observe('change-cancel',lambda s,n: l2.name in n and 'GPS-L2C' in n and {'l2c-cm-diagnostic','start-analysis'}<=s.keys() and s['start-analysis']['enabled'])
    select('replace',l5,'GPS-L5')
    select('odd-iq',odd,error='complete IQ pairs')
    select('wrong-file',l2.with_suffix('.ini'),error='beside the INI')
    select('recovered',l2,'GPS-L2C')
    click(state['clear-draft'])
    observe('confirm',lambda s,n:'clear-draft-cancel' in s)
    keys(hwnd,27)
    state = observe('clear-cancel',lambda s,n:'clear-draft-cancel' not in s and 'clear-draft' in s and l2.name in n)
    click(state['clear-draft'])
    state = observe('clear-again',lambda s,n:'clear-draft-confirm' in s)
    click(state['clear-draft-confirm'])
    observe('cleared',empty)
    drag([l2.with_suffix('.ini'),l2])
    observe('drop-pair',lambda s,n:l2.name in n and 'GPS-L2C' in n and {'l2c-cm-diagnostic','start-analysis'}<=s.keys() and s['start-analysis']['enabled'])
    drag([l5])
    observe('drop-replace',lambda s,n:l5.name in n and 'GPS-L5' in n and 'l2c-cm-diagnostic' not in s and
            {'l5-policy-value','start-analysis'}<=s.keys() and s['l5-policy-value']['name']=='Strict' and s['start-analysis']['enabled'])


l2 = fixture('实测界面 L2C.dat',10230000,1227600000,818400)
l5 = fixture('文件 L5.dat',30690000,1176450000,2455200)
odd = fixture('奇数 L2C.dat',10230000,1227600000,818399)
inputs = {p.name:frame.digest(p) for p in data.iterdir()}
log('inputs',generated=inputs)
baseline = setup()
with (root/'application.log').open('xb') as stream:
    app = subprocess.Popen([exe],env=env,cwd=root,stdout=stream,stderr=subprocess.STDOUT)
    reader = None
    try:
        hwnd = await_window(lambda h:describe(h)[0].startswith('GNSScope'),'open GNSScope')
        assert frame.message(hwnd,frame.WM_GETICON,0)
        assert user.SetWindowPos(hwnd,None,16,16,976,672,0x14)
        log('opened',title=describe(hwnd),geometry=frame.geometry(hwnd))
        reader = subprocess.Popen(['powershell.exe','-NoProfile','-NonInteractive','-Mta','-File',
                                  Path(__file__).with_name('picker-accessibility.ps1'),str(hwnd.value),str(app.pid)],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding='utf-8-sig')
        run()
        assert user.PostMessageW(hwnd,0x10,0,0) and app.wait(timeout=20)==0
    except Exception as e:
        target = active()
        log('failure',error=str(e),current=describe(target) if target else None)
        raise
    finally:
        if reader:
            reader.stdin.close()
            reader.wait(timeout=5)
        if app.poll() is None:
            app.kill()
            app.wait()
        assert inputs=={p.name:frame.digest(p) for p in data.iterdir()} and library()==baseline
        log('integrity',archive=baseline,queue=0,exit=app.returncode,unchanged=len(inputs))
