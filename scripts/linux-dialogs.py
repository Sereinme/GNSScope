"""Isolated Wayland, XDG FileChooser and AT-SPI checks on a stock Linux package."""
import csv
import hashlib
import importlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess as sp
import socket,struct
import sys
import time

assert os.environ['GITHUB_REF']=='refs/heads/qa/089-linux-picker'
assert os.environ['GITHUB_ACTIONS']=='true' and os.environ['GNSSCOPE_TEST_HOST']=='github-hosted'
assert os.environ['XDG_CURRENT_DESKTOP']=='GNSScopeTest' and os.environ['WAYLAND_DISPLAY'] and 'DISPLAY' not in os.environ
root = Path(os.environ['RUNNER_TEMP'])/'picker'
exe = Path('/usr/bin/gnsscope')
data = Path.cwd()/'data/qa/089/文件 测试'
data.mkdir(parents=True)
db = root/'isolated.sqlite3'
env = dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(db),GNSSCOPE_SPLASH='0')
trace = (root/'actions.jsonl').open('x',encoding='utf-8')
smoke = importlib.import_module('check-release-smoke')


def log(event,**kw):
    print(json.dumps(dict(event=event,ms=int(time.monotonic()*1000),**kw),ensure_ascii=False),file=trace,flush=True)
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


def sway(command):
    response=json.loads(call('swaymsg','-r',command))
    assert response and all(r['success'] for r in response),response


def windows():
    def visit(node):
        if node.get('pid'):yield node
        for child in node.get('nodes',[])+node.get('floating_nodes',[]):yield from visit(child)
    return list(visit(json.loads(call('swaymsg','-r','-t','get_tree'))))


def current():
    return next((w for w in windows() if w.get('focused')),{})


def wait(fn,desc,limit=24):
    end=time.monotonic()+limit
    while app.poll() is None and time.monotonic()<end:
        result=fn()
        if result: return result
        time.sleep(.2)
    raise RuntimeError((desc,app.poll()))


def active():
    return current().get('name') or ''


def pump(seconds):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        while GLib.MainContext.default().pending(): GLib.MainContext.default().iteration(False)
        time.sleep(.01)


def shot(name,stable=False):
    w=current()
    out='HEADLESS-2' if w and w['rect']['x']>=1740 else 'HEADLESS-1'
    args=['grim','-o',out,'-s','2' if out=='HEADLESS-2' else '1','-']
    if stable:
        # AT-SPI publishes the destination before the compositor finishes painting it.
        # Do not introduce input after a drop, selection, cancel or key press.
        pump(.35)
        end=time.monotonic()+14
        last=None
        repeats=0
        hashes=[]
        while True:
            data=sp.check_output(args,timeout=6)
            hashes.append(hashlib.sha256(data).hexdigest())
            repeats=repeats+1 if last==data else 0
            if repeats==2:break
            last=data
            if time.monotonic()>end:
                (root/(name+'-unstable.png')).write_bytes(data)
                raise RuntimeError(('unstable surface',name,hashes))
            pump(.35)
        log('stable',stage=name,frames=hashes)
        assert workbench()
    else:
        data=sp.check_output(args,timeout=6)
    (root/(name+'.png')).write_bytes(data)
    log('surface',stage=name,output=out,windows=[{k:n.get(k) for k in ('name','app_id','shell','pid','rect','focused','id')} for n in windows()])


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
                              checked=states.contains(Atspi.StateType.CHECKED),selected=states.contains(Atspi.StateType.SELECTED),
                              focusable=states.contains(Atspi.StateType.FOCUSABLE),focused=focused))
        for child in children(node): visit(child,depth+1)
    for node in children(Atspi.get_desktop(0)):
        apps.append([node.get_name(),node.get_process_id()])
        if node.get_process_id()==app.pid: visit(node,0)
    return items,apps


def stage(name,check):
    end=time.monotonic()+18
    last=None
    while True:
        pump(.35)
        try:
            items,apps=snapshot()
        except GLib.Error as err:
            if time.monotonic()>end: raise
            print('AT-SPI transition',str(err)[:120]);continue
        keys={n['key']:n for n in items if n['key']}
        names={n['name'] for n in items}
        matched=check(keys,names)
        current=[n for n in items if n['role']!='tool tip']
        ok=matched and current==last
        last=current if matched else None
        if ok or time.monotonic()>=end:
            stable=ok and name not in ('blocked','saved')
            shot(name,stable)
            if stable:
                assert [n for n in snapshot()[0] if n['role']!='tool tip']==current,name
                if name in ('blank','first','confirm','cleared'):
                    # Keep the app idle. Then compare an ordinary pointer crossing, with no clicks.
                    pump(5)
                    shot(name+'-idle')
                    seat.move(380,700)
                    pump(.6)
                    seat.move(15,15)
                    pump(.8)
                    shot(name+'-motion')
                    assert [n for n in snapshot()[0] if n['role']!='tool tip']==current,name
            log('tree',stage=name,matched=bool(ok),count=len(items),focus=[n['key'] for n in items if n['focused']],apps=apps,items=items)
            assert ok,(name,sorted(keys)[:50],sorted(names)[:50])
            return items


class TestSeat:
    """Keep both input devices attached across focus changes on the private Sway seat."""
    def __init__(self):
        runtime=root.parent/'desktop'
        assert os.environ.get('WLR_BACKENDS')=='headless' and Path(os.environ['XDG_RUNTIME_DIR'])==runtime
        display=os.environ['WAYLAND_DISPLAY']
        assert display.startswith('wayland-') and display[8:].isdigit()
        self.conn=socket.socket(socket.AF_UNIX)
        self.conn.settimeout(4)
        self.conn.connect(str(runtime/display))
        self.send(1,1,2)
        self.send(1,0,3)
        interfaces={}
        while True:
            obj,code,size=struct.unpack('IHH',self.conn.recv(8,socket.MSG_WAITALL))
            payload=self.conn.recv(size-8,socket.MSG_WAITALL)
            if obj==3:break
            if obj==2 and code==0:
                index,length=struct.unpack_from('II',payload)
                interfaces[payload[8:7+length].decode()]=index
        for idx,name in enumerate(('wl_seat','zwp_virtual_keyboard_manager_v1','zwlr_virtual_pointer_manager_v1'),4):
            raw=name.encode()+b'\0'
            self.send(2,0,interfaces[name],len(raw),raw.ljust((len(raw)+3)&~3,b'\0'),1,idx)
        self.send(5,0,4,7)
        self.send(6,0,4,8)
        layout=sp.check_output(['xkbcli','compile-keymap','--layout','us'])+b'\0'
        assert layout.startswith(b'xkb_keymap')
        fd=os.memfd_create('qa-layout')
        try:
            assert os.write(fd,layout)==len(layout)
            os.lseek(fd,0,0)
            self.send(7,0,1,len(layout),fd=fd)
        finally:os.close(fd)
        self.send(7,2,0,0,0,0)
        self.move(15,15)
        time.sleep(.3)
        inputs=json.loads(call('swaymsg','-r','-t','get_inputs'))
        log('seat',devices=[(i['name'],i['type']) for i in inputs])
        assert {'keyboard','pointer'}<={i['type'] for i in inputs}

    def send(self,obj,op,*args,fd=None):
        data=b''.join(v if isinstance(v,bytes) else struct.pack('I',v) for v in args)
        packet=struct.pack('IHH',obj,op,len(data)+8)+data
        fds=[] if fd is None else [(socket.SOL_SOCKET,socket.SCM_RIGHTS,struct.pack('i',fd))]
        assert self.conn.sendmsg([packet],fds)==len(packet)

    @staticmethod
    def now():return int(time.monotonic()*1000) & 0xffffffff

    def move(self,x,y):
        self.send(8,1,self.now(),x,y,3480,1060)
        self.send(8,4)

    def button(self,pressed):
        self.send(8,2,self.now(),272,int(pressed))
        self.send(8,4)


def key(name):
    *mods,k=name.split('+')
    codes={'Escape':1,'Tab':15,'e':18,'o':24,'Return':28,'a':30,'l':38,'v':47,'n':49,'comma':51,'space':57,'F4':62}
    mask=sum({'ctrl':4,'alt':8}[m] for m in mods)
    seat.send(7,2,mask,0,0,0)
    pump(.05)
    seat.send(7,1,seat.now(),codes[k],1)
    pump(.05)
    seat.send(7,1,seat.now(),codes[k],0)
    seat.send(7,2,0,0,0,0)
    pump(.18)


def workbench():
    w=current()
    return (w.get('name') or '').startswith('GNSScope') and w['pid']==app.pid and w['shell']=='xdg_shell'


def dialog(label,path=None,save=False):
    assert workbench()
    key('ctrl+e' if save else 'ctrl+o')
    title='Export visible run observations' if save else 'Choose IQ or real recording'
    wait(lambda:active()==title,'open '+title)
    pump(.5)
    pid=current()['pid']
    portal=Path(f'/proc/{pid}/exe').resolve().name
    assert pid!=app.pid and 'portal' in portal,portal
    if path:
        key('ctrl+l')
        key('ctrl+a')
        sp.run(['wl-copy',str(path)],stdout=sp.DEVNULL,stderr=sp.DEVNULL,check=True,timeout=8)
        assert call('wl-paste','-n')==str(path)
        key('ctrl+v')
        pump(.55)
    shot(label+'-panel')
    log('dialog',title=title,source=portal,path=path.name if path else None)
    key('Return' if path else 'Escape')
    wait(workbench,'restore focus after '+label)
    log('returned',stage=label)


def drag(label,paths):
    assert all(p.is_file() and p.parent==data for p in paths)
    source=Gtk.Window(title='I-Q test source')
    source.set_decorated(False)
    source.set_default_size(215,76)
    widget=Gtk.EventBox()
    widget.add(Gtk.Label(label='Recording source'))
    source.add(widget)
    widget.drag_source_set(Gdk.ModifierType.BUTTON1_MASK,[Gtk.TargetEntry.new('text/uri-list',0,1)],Gdk.DragAction.COPY)
    sent=[]
    result=[]
    def on_request(widget,ctx,selection,info,t):
        sent.append(selection.set_uris([p.as_uri() for p in paths]))
    def on_end(widget,ctx):
        result.append(int(ctx.get_selected_action()))
    widget.connect('drag-data-get',on_request)
    widget.connect('drag-end',on_end)
    source.show_all()
    try:
        pump(.4)
        window,=[w for w in windows() if w['pid']==os.getpid() and w['name']=='I-Q test source']
        sway(f"[con_id={window['id']}] move position 30 720")
        pump(.5)
        seat.move(125,750)
        pump(.2)
        seat.button(True)
        try:
            pump(.2)
            for i in range(1,26):
                seat.move(125+24*i,750-16*i)
                pump(.04)
            pump(.45)
            shot(label+'-hover')
        finally: seat.button(False)
        for _ in range(50):
            if result:break
            pump(.08)
        log('drag',files=[p.name for p in paths],sent=sent,action=result)
        assert sent and all(sent) and result==[int(Gdk.DragAction.COPY)]
    finally:
        source.destroy()
        pump(.25)


def run():
    wait(workbench,'find GNSScope',45)
    log('opened',title=active(),geometry=current()['rect'])
    sway('[pid='+str(app.pid)+'] floating enable, border none, resize set width 1568 px height 900 px, move position center')
    ready=lambda s,n: 'launch-screen' not in s and 'Replay · Complete' in n and 'T + 4.000 s' in n
    def roundtrip(name,check):
        for output in (2,1):
            sway('move container to output HEADLESS-'+str(output))
            sway('focus output HEADLESS-'+str(output))
            wait(workbench,'return to moved window')
            pump(1)
            assert (current()['rect']['x']>=1740)==(output==2)
            stage(name+'-display-'+str(output),check)
    stage('replay',ready)
    roundtrip('replay',ready)
    dialog('cancel')
    stage('replay-cancel',ready)
    dialog('cancel-save',save=True)
    stage('save-cancel',ready)
    assert list(root.glob('*.csv'))==[root/'reference.csv']
    folder=root/'只读 目录'
    folder.mkdir()
    export=folder/'观测 数据.csv'
    folder.chmod(0o555)
    try:
        assert not os.access(folder,os.W_OK)
        dialog('unwritable',export,True)
        stage('blocked',lambda s,n:ready(s,n) and 'notice' in s and 'Could not save CSV' in s['notice']['name'] and 'os error 13' in s['notice']['name'])
        assert not list(folder.iterdir()) and library()==before
    finally: folder.chmod(0o755)
    dialog('save',export,True)
    wait(lambda:export.is_file() and export.read_bytes()==(root/'reference.csv').read_bytes(),'export')
    stage('saved',lambda s,n:ready(s,n) and 'notice' in s and 'CSV saved' in s['notice']['name'] and export.name in s['notice']['name'])
    export.rename(root/export.name)
    log('saved',bytes=(root/export.name).stat().st_size,csv=digest(root/export.name),recovered=True)
    key('ctrl+n')
    empty=lambda s,n:'Choose recording…' in n and 'Clear draft' not in n and 'choose-data' in s and s['choose-data']['focused'] and not s.get('start-analysis',{}).get('enabled',True)
    stage('blank',empty)
    dialog('blank-cancel')
    stage('blank-cancel',empty)
    def good(p,band):
        return lambda s,n:(p.name in n and band in n and 'Clear draft' in n and 'LabSat 4 INI' in n and ('CM diagnostic' in n)==(band=='GPS-L2C') and
            s.get('start-analysis',{}).get('enabled') and 'signal-readout' in s and not s['signal-readout']['focusable'] and
            (band!='GPS-L5' or s.get('l5-policy-value',{}).get('name')=='Strict'))
    dialog('select',l2)
    stage('first',good(l2,'GPS-L2C'))
    dialog('change-cancel')
    stage('change-cancel',good(l2,'GPS-L2C'))
    roundtrip('draft',good(l2,'GPS-L2C'))
    dialog('replace',l5)
    stage('replace',good(l5,'GPS-L5'))
    for label,p,reason in [('odd-iq',odd,'complete IQ pairs'),('wrong-file',l2.with_suffix('.ini'),'beside the INI')]:
        dialog(label,p)
        stage(label,lambda s,n:p.name in n and any(reason in txt for txt in n) and not s.get('start-analysis',{}).get('enabled',True))
    dialog('recover',l2)
    stage('recovered',good(l2,'GPS-L2C'))
    def focused(k):return lambda s,n:k in s and s[k]['focused']
    key('Tab')
    stage('clear-focus',focused('clear-draft'))
    key('Return')
    stage('confirm',focused('clear-draft-cancel'))
    key('Escape')
    stage('clear-cancel',lambda s,n:focused('clear-draft')(s,n) and good(l2,'GPS-L2C')(s,n))
    key('space')
    stage('clear-again',focused('clear-draft-cancel'))
    key('Tab')
    stage('clear-accept',focused('clear-draft-confirm'))
    key('Return')
    stage('cleared',empty)
    drag('pair',[l2.with_suffix('.ini'),l2])
    stage('drop-pair',good(l2,'GPS-L2C'))
    drag('single',[l5])
    stage('drop-replace',good(l5,'GPS-L5'))
    # A frozen partial transition can yield any number of identical frames.
    # Compare independently reached states as well as post-input redraws.
    for left,right in [('blank','cleared'),('clear-focus','clear-cancel'),('confirm','clear-again')]:
        assert (root/(left+'.png')).read_bytes()==(root/(right+'.png')).read_bytes(),(left,right)
    # Pixman includes the software cursor. Its hotspot moves from (15,15)
    # to (725,350) during the actual drag. Retain both unmodified captures.
    from PIL import Image, ImageChops, ImageDraw
    for left,right in [('first','drop-pair'),('replace','drop-replace')]:
        a,b=[Image.open(root/(name+'.png')).convert('RGB') for name in (left,right)]
        assert a.size==b.size==(1740,1060)
        delta=ImageChops.difference(a,b)
        draw=ImageDraw.Draw(delta)
        for x,y in [(15,15),(725,350)]:
            draw.rectangle((x-1,y,x+14,y+22),fill='black')
        assert not delta.getbbox(),(left,right,delta.getbbox())
    for stage_name in ('blank','first','confirm','cleared'):
        assert len({(root/(stage_name+suffix+'.png')).read_bytes() for suffix in ('','-idle','-motion')})==1,stage_name
    log('equal-images',pairs=5,triples=4)
    key('alt+F4')
    assert app.wait(timeout=20)==0


log('version',system=call('lsb_release','-ds'),version=call('dpkg-query','-W','gnsscope'))
seat=TestSeat()
call('dbus-update-activation-environment','WAYLAND_DISPLAY','XDG_CURRENT_DESKTOP','XDG_RUNTIME_DIR','XDG_CONFIG_HOME','XDG_SESSION_TYPE','GDK_BACKEND','LANG')
if os.environ['QA_MODE']=='reduced':
    call('gsettings','set','org.gnome.desktop.interface','enable-animations','false')
    assert call('gsettings','get','org.gnome.desktop.interface','enable-animations')=='false'
call('gdbus','call','--session','--dest','org.a11y.Bus','--object-path','/org/a11y/bus','--method','org.freedesktop.DBus.Properties.Set','org.a11y.Status','IsEnabled','<true>')
import gi
gi.require_version('Gtk','3.0')
gi.require_version('Atspi','2.0')
from gi.repository import Gtk,Gdk,GLib,Atspi
Atspi.init()
portal=call('gdbus','introspect','--session','--dest','org.freedesktop.portal.Desktop','--object-path','/org/freedesktop/portal/desktop')
assert 'org.freedesktop.portal.FileChooser' in portal
animations=call('gsettings','get','org.gnome.desktop.interface','enable-animations')
setting=sp.run(['gdbus','call','--session','--dest','org.freedesktop.portal.Desktop','--object-path','/org/freedesktop/portal/desktop','--method','org.freedesktop.portal.Settings.Read','org.gnome.desktop.interface','enable-animations'],capture_output=True,text=True,timeout=8)
log('animation-setting',local=animations,portal=setting.stdout.strip(),err=setting.stderr.strip()[:150])
assert animations==('false' if os.environ['QA_MODE']=='reduced' else 'true')
if setting.returncode==0:assert animations in setting.stdout
l2=fixture('实测界面 L2C.dat',10230000,1227600000,818400)
l5=fixture('文件 L5.dat',30690000,1176450000,2455200)
odd=fixture('奇数 L2C.dat',10230000,1227600000,818399)
inputs={p.name:digest(p) for p in data.iterdir()}
log('inputs',generated=inputs)
before=setup()
env.update(RUNE_GPU_LOG='1',WAYLAND_DEBUG='client')
if os.environ['QA_MODE']=='gpu':env['RUNE_CPU_FIRST']='0'
log('render',mode=os.environ['QA_MODE'])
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
