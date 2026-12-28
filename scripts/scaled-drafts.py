"""Run the existing draft assertions against a verified binary on a fresh hosted machine."""
import hashlib, importlib, json, os, sqlite3, struct, subprocess, sys, time, traceback, zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
out = root/'target/qa/scales'
fixtures = root/'data/qa/089/scaled'
os.environ['GNSSCOPE_QA_FIXTURES'] = str(fixtures)
draft = importlib.import_module('check-analysis-draft')
ui = draft.ui


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def unpack(before=False):
    package = Path(os.environ['RUNNER_TEMP'])/('before' if before else 'candidate')
    if sys.platform == 'win32':
        src = package/'GNSScope-v0.8.9-windows-x86_64-portable.zip'
        assert digest(src)=='2f42a3c32cab1b75272f9012213638210ef2a704d91651fc469b0711297ee788'
        with zipfile.ZipFile(src) as z:
            z.extractall(package/'portable')
        exe = package/'portable/GNSScope.exe'
        assert digest(exe)=='c2698ac9eeaa318dcf7edbf421bb11057fc366eeb2eac402b5d72bd5f49fb892'
    else:
        assert sys.platform == 'linux'
        src = package/'GNSScope-v0.8.9-linux-x86_64.deb'
        assert digest(src)==('20803e1cd1a1254ec9c9576a1bb226924861d88edae32d23264ed229e87be38e' if before else '1645af2edd57af1f10ec826cb0981a6639d57b47023176f728346095756e43d3')
        subprocess.run(['dpkg-deb','--extract',src,package/'extracted'],check=True)
        exe = package/'extracted/usr/bin/gnsscope'
        assert digest(exe)==('7d8e705705ad1430a6ba9d4645f9f74eff8dda080509b337818fcebc1e3f9115' if before else '4cf42556e5d51ac121b7cc7a55dab6af0c23dafb493f07ac113751df5526a300')
        if before:return exe
        os.environ['XDG_RUNTIME_DIR'] = str(out/'xdg')
        (out/'xdg').mkdir(mode=0o700)
        for key in ('DISPLAY','WAYLAND_DISPLAY'):
            os.environ.pop(key,None)
    return exe


def inputs():
    data = fixtures/'data/labsat4'
    data.mkdir(parents=True)
    for iq,rate,freq in [(draft.L1,10230000,1575420000),(draft.L5,30690000,1176450000),(draft.L2,10230000,1227600000)]:
        assert iq.parent==data and not iq.exists()
        iq.write_bytes(bytes(rate*2//25))
        iq.with_suffix('.ini').write_bytes(f'''#LS4 config file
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
CFA={freq}
BUF_SIZE_A=64
[channel B]
BUF_SIZE_B=0
[channel C]
BUF_SIZE_C=0
'''.replace('\n','\r\n').encode())
    return data


def wait_for_inspection(events):
    # Drop and open complete on worker threads. Stop the virtual clock until
    # the corresponding configuration has mounted, before checking focus.
    result=[]
    for i,event in enumerate(events):
        result.append(event)
        if 'drop_files' in event:filename=event['drop_files']['paths'][0]
        elif event.get('type')=='file-dialog':filename=event['path']
        else:continue
        key={draft.L1.name:'format-int8-selection',draft.L5.name:'l5-policy-value',
             draft.L2.name:'l2c-mode','station.iq':'signal-l1ca'}[Path(filename).name]
        result.append(dict(type='mark',name='inspected-'+str(i),key=key,wait_s=20,t=event['t']+.25))
    return result


def render(exe,db,scale,lang,theme,size,settings=False):
    w,h = size
    path = db.parent/('settings' if settings else str(w))
    path.mkdir()
    events, shots = [], []
    def action(event):
        if isinstance(event,str):event=dict(type='tap',key=event,wait_s=20)
        events.append(dict(event,t=.25+len(events)*.75))
    if settings:
        for key in ('language-'+lang,'settings-appearance','scheme-'+theme): action(key)
    else:
        if w<1080: action('nav-runs')
        action('new-analysis')
        for file in (draft.L1,draft.L5,draft.L2):
            shots.append(len(events)*.75)
            action(draft.drop(file))
        shots.append(len(events)*.75)
        action('open-iq')
        action(ui.dialog(path/'offline'/'station.iq'))
        shots.append(len(events)*.75)
        action('open-iq')
        action(dict(type='file-dialog-cancel'))
        shots.append(len(events)*.75)
        action('open-iq')
        action(ui.dialog(draft.L2))
    ui.save(path/'script.json',wait_for_inspection(events))
    args = [exe,'--size',f'{w}x{h}','--scale',str(scale),'--fps','4','--settle','--script','script.json',
            '--at',str(1+len(events)*.75),'--tree','tree.json','--snap','screen.png']
    if settings:args.extend(['--window','settings'])
    else:args.extend(['--tree-at',','.join(map(str,shots))])
    if sys.platform=='darwin':args.append('--chrome')
    start=time.monotonic()
    with (path/'render.log').open('xb') as log:
        subprocess.run(args,cwd=path,env=dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(db),GNSSCOPE_SPLASH='0'),
                       stdout=log,stderr=log,check=True,timeout=170)
    with (path/'screen.png').open('rb') as f:header=f.read(24)
    assert header[:8]==b'\x89PNG\r\n\x1a\n' and all(abs(x-y*scale)<=1 for x,y in zip(struct.unpack('>II',header[16:24]),size))
    states = []
    for i in range(len(shots)+1):
        tree=json.loads((path/(f'tree.{i}.json' if i<len(shots) else 'tree.json')).read_bytes())
        assert not tree['warnings'] and tree['scale']==scale and all(abs(x-y)<1 for x,y in zip(tree['viewport'],size)),(i,tree['warnings'],tree['viewport'])
        keys=ui.screen(tree)
        assert keys['settings-window' if settings else 'workbench']['fill']==('#f2f2f4ff' if theme=='light' else '#111214ff')
        if settings:continue
        first='choose-data' if i==0 and w>=1080 else 'open-iq'
        assert keys[first]['focused'],(i,first,[k for k,v in keys.items() if v.get('focused')])
        if i in (4,5):
            err=keys['draft-error']
            assert not err.get('textCut') and ('更换文件' if lang=='zh' else 'Change file') in err['text']
            assert keys['draft-source']['text']=='station.iq' and not keys['start-analysis']['focusable']
        else:
            draft.verify(tree,[None,draft.L1,draft.L5,draft.L2,None,None,draft.L2][i],lang=='zh')
        if i:
            a,b=keys['open-iq'],keys['clear-draft']
            assert a['focusable'] and b['focusable'] and all(draft.inside(v,keys['workbench']) for v in (a,b))
            assert a['rect'][3]==b['rect'][3]==32 and a['rect'][0]+a['rect'][2]<=b['rect'][0]
        states.append({k:keys[k]['rect'] for k in ('open-iq','clear-draft','draft-source','choose-data','signal-readout','signal-selector') if k in keys})
    print(path.relative_to(out),len(shots)+1,'trees',round(time.monotonic()-start,2),'s',flush=True)
    return dict(views=len(shots)+1,rects=states,image=digest(path/'screen.png'))


def keyboard(exe,db,scale,lang,size,before=False):
    w,h=size
    path=db.parent/str(w)/('before' if before else 'keyboard')
    path.mkdir()
    start=(['nav-runs'] if w<1080 else [])+['new-analysis',draft.drop(draft.L1)]
    order=['clear-draft']+([] if w<1080 else ['load-settings','save-settings','preset-recording'])+['signal-l1ca']
    names=['Tab']*len(order)+['End','Enter','Home',' ']
    steps=start+[draft.key(k) for k in names]
    events=[dict(dict(type='tap',key=k,wait_s=20) if isinstance(k,str) else k,t=.25+i*.75) for i,k in enumerate(steps)]
    times=[e['t']+.5 for e in events[len(start)-1:-1]]
    ui.save(path/'script.json',wait_for_inspection(events))
    args=[exe,'--size',f'{w}x{h}','--scale',str(scale),'--fps','4','--settle','--script','script.json',
          '--at',str(len(events)*.75+.5),'--tree','tree.json','--tree-at',','.join(map(str,times)),'--snap','l1.png']
    if sys.platform=='darwin':args.append('--chrome')
    with (path/'render.log').open('xb') as log:
        subprocess.run(args,cwd=path,env=dict(os.environ,GNSSCOPE_RUNE_LIBRARY=str(db),GNSSCOPE_SPLASH='0'),
                       stdout=log,stderr=log,check=True,timeout=170)
    focus=['open-iq',*order,'signal-l1c','signal-l1c','signal-l1ca','signal-l1ca']
    selected=['signal-l1ca']*(len(order)+2)+['signal-l1c','signal-l1c','signal-l1ca']
    for i,(target,choice) in enumerate(zip(focus,selected,strict=True)):
        t=json.loads((path/('tree.json' if i==len(times) else f'tree.{i}.json')).read_bytes())
        assert not t['warnings'] and t['scale']==scale and all(abs(x-y)<1 for x,y in zip(t['viewport'],size))
        keys=ui.screen(t)
        assert [k for k,v in keys.items() if v.get('focused')]==[target],(i,target)
        assert [k for k,v in keys.items() if k.startswith('signal-') and v.get('itemSelected')]==[choice],(i,choice)
        assert keys['draft-source']['text']==draft.L1.name and keys['start-analysis']['focusable']
        group=keys['signal-selector']['rect']
        a,b=(keys[k]['rect'] for k in ('signal-l1ca','signal-l1c'))
        if before:
            assert group[3]==54 and b[1]-a[1]==26 and a[0]==b[0],(i,group,a,b)
        else:
            draft.verify(t,draft.L1,lang=='zh')
            assert group[3]==28 and a[0]+a[2]<=b[0] and abs(a[1]-b[1])<.1,(i,group,a,b)
        for k in ('signal-l1ca','signal-l1c'):
            text,=[v for v in t['elements'] if v.get('text') and v['path'].startswith(keys[k]['path']+'/')]
            assert not text.get('textCut') and draft.inside(text,keys[k]) and draft.inside(keys[k],keys['draft-scroll'])
    return dict(views=len(focus),image=digest(path/'l1.png'),group=group,first=a,last=b)


def run(exe,scale,styles=('zh-light','en-dark','en-light','zh-dark'),data=None,previous=None):
    if data is None:data=inputs()
    before={f.name:digest(f) for f in data.iterdir()}
    report=dict(exe=digest(exe),scale=scale,inputs=before,good={},errors={})
    if previous:report['previous']=digest(previous)
    for style in styles:
        lang,theme=style.split('-')
        db=out/style/'library.sqlite3'
        db.parent.mkdir()
        for size in [(744,488),*draft.SIZES]:
            name=f'{style}/{size[0]}'
            try:
                report['good'][name]=render(exe,db,scale,lang,theme,size,size[0]==744)
                if size[0]!=744:
                    report['good'][name]['keys']=keyboard(exe,db,scale,lang,size)
                    if previous:report['good'][name]['before']=keyboard(previous,db,scale,lang,size,True)
            except Exception:
                report['errors'][name]=traceback.format_exc()
                print(name,report['errors'][name],flush=True)
                if size[0]==744:break
        assert ui.table(db)=={}
        with sqlite3.connect(db.as_uri()+'?mode=ro&immutable=1',uri=True) as conn:
            assert conn.execute('pragma integrity_check').fetchall()==[('ok',)]
            assert not conn.execute("select 1 from workbench_preferences where name='pending'").fetchall()
    assert before=={f.name:digest(f) for f in data.iterdir()}
    ui.save(out/'summary.json',report)
    assert not report['errors'] and len(report['good'])==len(styles)*6


if __name__=='__main__':
    assert os.environ['GNSSCOPE_TEST_HOST']=='github-hosted' and os.environ['GITHUB_REF']=='refs/heads/qa/089-scales'
    out.mkdir(parents=True)
    scale=int(sys.argv[1])/100
    run(unpack(),scale,previous=unpack(True) if sys.platform=='linux' and scale==1.5 else None)
