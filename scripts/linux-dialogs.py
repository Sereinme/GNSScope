"""Isolated X11, XDG FileChooser and AT-SPI checks on a stock Linux package."""
import csv
import hashlib
import importlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess as sp
import sys
import time

assert os.environ['GITHUB_REF']=='refs/heads/qa/089-linux-picker'
assert os.environ['GITHUB_ACTIONS']=='true' and os.environ['GNSSCOPE_TEST_HOST']=='github-hosted'
assert os.environ['XDG_CURRENT_DESKTOP']=='GNSScopeTest' and os.environ['DISPLAY']
root = Path(os.environ['RUNNER_TEMP'])/'picker'
exe = Path('/usr/bin/gnsscope')
data = Path.cwd()/'data/qa/089/文件 测试'
data.mkdir(parents=True)
db = root/'isolated.sqlite3'
env = dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(db))
trace = (root/'actions.jsonl').open('x',encoding='utf-8')
smoke = importlib.import_module('check-release-smoke')


def log(event,**kw):
    print(json.dumps(dict(event=event,**kw),ensure_ascii=False),file=trace,flush=True)
    print(event,str(kw)[:330],flush=True)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def library():
    conn=sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)
    try:
        assert conn.execute('pragma integrity_check').fetchall()==[('ok',)]
        assert not conn.execute("select * from workbench_preferences where name='pending'").fetchall()
        record,=conn.execute('select * from analysis_runs').fetchall()
        return hashlib.sha256(repr(record).encode()).hexdigest()
    finally:
        conn.close()


def setup():
    ready=dict(type='mark',name='run-ready',key='timeline-annotations',wait_s=25)
    reference=root/'reference.csv'
    for name,events in [('seed',[smoke.tap('configuration-tab'),smoke.tap('demo-observations'),ready]),
                        ('reference',[ready,smoke.shortcut('e'),dict(type='file-dialog',path=str(reference))])]:
        script=root/(name+'.json')
        script.write_text(json.dumps([dict(e,t=.25+.75*i) for i,e in enumerate(events)]))
        sp.run([exe,'--size','1568x900','--scale','1','--fps','4','--settle','--at','3.25','--script',script,
                '--tree',root/(name+'.tree.json'),'--snap',root/(name+'.png')],env=env,cwd=root,check=True,timeout=120)
        if name=='seed': before=library()
    with reference.open(encoding='utf-8',newline='') as f:
        rows=list(csv.DictReader(f))
    assert library()==before and len(rows)==960 and {r['source'] for r in rows}=={'simulated'}
    log('seed',binary=digest(exe),archive=before,rows=len(rows),csv=digest(reference))
    return before


def fixture(name,rate,center,size):
    p=data/name
    p.write_bytes(bytes(size))
    p.with_suffix('.ini').write_text(f'''#LS4 config file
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
''',encoding='ascii',newline='\r\n')
    return p


def call(*args):
    return sp.check_output(args,text=True,timeout=25).strip()


def xdo(*args):
    return call('xdotool',*map(str,args))


def wait(fn,desc,limit=24):
    end=time.monotonic()+limit
    while app.poll() is None and time.monotonic()<end:
        result=fn()
        if result: return result
        time.sleep(.2)
    raise RuntimeError((desc,app.poll()))


def active():
    try: return xdo('getactivewindow','getwindowname')
    except sp.CalledProcessError: return ''


def pump(seconds):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        while GLib.MainContext.default().pending(): GLib.MainContext.default().iteration(False)
        time.sleep(.01)


def shot(name):
    root_win=Gdk.get_default_root_window()
    image=Gdk.pixbuf_get_from_window(root_win,0,0,root_win.get_width(),root_win.get_height())
    image.savev(str(root/(name+'.png')),'png',[],[])


def children(node):
    for i in range(node.get_child_count()):
        item=node.get_child_at_index(i)
        if item: yield item


def snapshot():
    items=[]
    apps=[]
    def visit(node,depth):
        assert depth<65 and len(items)<3000
        states=node.get_state_set()
        key=node.get_accessible_id() if hasattr(node,'get_accessible_id') else ''
        name=node.get_name() or ''
        focused=states.contains(Atspi.StateType.FOCUSED)
        if name or key or focused:
            items.append(dict(key=key,name=name,role=node.get_role_name(),enabled=states.contains(Atspi.StateType.ENABLED),
                              focusable=states.contains(Atspi.StateType.FOCUSABLE),focused=focused))
        for child in children(node): visit(child,depth+1)
    for node in children(Atspi.get_desktop(0)):
        apps.append([node.get_name(),node.get_process_id()])
        if node.get_process_id()==app.pid: visit(node,0)
    return items,apps


def stage(name,check):
    end=time.monotonic()+18
    while True:
        pump(.35)
        try:
            items,apps=snapshot()
        except GLib.Error as err:
            if time.monotonic()>end: raise
            print('AT-SPI transition',str(err)[:120]);continue
        keys={n['key']:n for n in items if n['key']}
        names={n['name'] for n in items}
        ok=check(keys,names)
        if ok or time.monotonic()>=end:
            shot(name)
            log('tree',stage=name,matched=bool(ok),count=len(items),focus=[n['key'] for n in items if n['focused']],apps=apps,items=items)
            assert ok,(name,sorted(keys)[:50],sorted(names)[:50])
            return items


def key(name):
    xdo('key','--clearmodifiers','--delay','55',name)
    pump(.18)


def workbench():
    return active().startswith('GNSScope') and xdo('getactivewindow','getwindowpid')==str(app.pid)


def dialog(label,path=None,save=False):
    assert workbench()
    key('ctrl+e' if save else 'ctrl+o')
    title='Export visible run observations' if save else 'Choose IQ or real recording'
    wait(lambda:active()==title,'open '+title)
    pump(.5)
    pid=int(xdo('getactivewindow','getwindowpid'))
    portal=Path(f'/proc/{pid}/exe').resolve().name
    assert pid!=app.pid and 'portal' in portal,portal
    if path:
        key('ctrl+l')
        key('ctrl+a')
        clipboard=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
        clipboard.set_text(str(path),-1)
        key('ctrl+v')
        pump(.55)
    shot(label+'-panel')
    log('dialog',title=title,source=portal,path=path.name if path else None)
    key('Return' if path else 'Escape')
    wait(workbench,'restore focus after '+label)
    log('returned',stage=label)


def run():
    wait(workbench,'find GNSScope',45)
    log('opened',title=active(),geometry=xdo('getactivewindow','getwindowgeometry'))
    ready=lambda s,n: 'Replay · Complete' in n and 'T + 4.000 s' in n
    stage('replay',ready)
    dialog('cancel')
    stage('replay-cancel',ready)
    dialog('cancel-save',save=True)
    assert list(root.glob('*.csv'))==[root/'reference.csv']
    export=root/'观测 数据.csv'
    dialog('save',export,True)
    wait(lambda:export.is_file() and export.read_bytes()==(root/'reference.csv').read_bytes(),'export')
    log('saved',bytes=export.stat().st_size,csv=digest(export))
    key('ctrl+n')
    empty=lambda s,n:'Choose recording…' in n and 'Clear draft' not in n
    stage('blank',empty)
    dialog('blank-cancel')
    stage('blank-cancel',empty)
    def good(p,band):
        return lambda s,n:p.name in n and band in n and 'Clear draft' in n and 'LabSat 4 INI' in n and ('CM diagnostic' in n)==(band=='GPS-L2C')
    dialog('select',l2)
    stage('first',good(l2,'GPS-L2C'))
    dialog('change-cancel')
    stage('change-cancel',good(l2,'GPS-L2C'))
    dialog('replace',l5)
    stage('replace',good(l5,'GPS-L5'))
    for label,p,reason in [('odd-iq',odd,'complete IQ pairs'),('wrong-file',l2.with_suffix('.ini'),'beside the INI')]:
        dialog(label,p)
        stage(label,lambda s,n:p.name in n and any(reason in txt for txt in n))
    dialog('recover',l2)
    stage('recovered',good(l2,'GPS-L2C'))
    key('alt+F4')
    assert app.wait(timeout=20)==0


log('version',system=call('lsb_release','-ds'),version=call('dpkg-query','-W','gnsscope'))
call('dbus-update-activation-environment','DISPLAY','XAUTHORITY','XDG_CURRENT_DESKTOP','XDG_RUNTIME_DIR','XDG_CONFIG_HOME','XDG_SESSION_TYPE','GDK_BACKEND','LANG')
wm=sp.Popen(['openbox','--sm-disable'])
call('gdbus','call','--session','--dest','org.a11y.Bus','--object-path','/org/a11y/bus','--method','org.freedesktop.DBus.Properties.Set','org.a11y.Status','IsEnabled','<true>')
import gi
gi.require_version('Gtk','3.0')
gi.require_version('Atspi','2.0')
from gi.repository import Gtk,Gdk,GLib,Atspi
Atspi.init()
portal=call('gdbus','introspect','--session','--dest','org.freedesktop.portal.Desktop','--object-path','/org/freedesktop/portal/desktop')
assert 'org.freedesktop.portal.FileChooser' in portal
l2=fixture('实测界面 L2C.dat',10230000,1227600000,818400)
l5=fixture('文件 L5.dat',30690000,1176450000,2455200)
odd=fixture('奇数 L2C.dat',10230000,1227600000,818399)
inputs={p.name:digest(p) for p in data.iterdir()}
log('inputs',generated=inputs)
before=setup()
with (root/'app.log').open('xb') as stream:
    app=sp.Popen([exe],env=env,cwd=root,stdout=stream,stderr=sp.STDOUT)
    try:
        run()
    except Exception as e:
        log('failure',title=active(),error=str(e)[:500])
        shot('failed')
        raise
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=10)
        assert library()==before and {p.name:digest(p) for p in data.iterdir()}==inputs
        log('integrity',archive=before,unchanged=len(inputs),queue=0,exit=app.returncode)
        wm.terminate()
