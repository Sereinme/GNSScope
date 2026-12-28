"""Private, software-rendered Wayland compositor on the disposable CI machine."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time

assert os.environ['GNSSCOPE_TEST_HOST']=='github-hosted' and os.environ['GITHUB_REF']=='refs/heads/qa/089-linux-picker'
assert 'DISPLAY' not in os.environ and 'WAYLAND_DISPLAY' not in os.environ
root=Path(os.environ['RUNNER_TEMP'])/'picker'
runtime=Path(os.environ['XDG_RUNTIME_DIR'])
assert runtime==root.parent/'desktop' and runtime.stat().st_mode & 0o777 == 0o700
assert not list(runtime.glob('wayland-*')) and not list(runtime.glob('sway-ipc.*.sock'))
cfg=root/'sway.conf'
cfg.write_text('''xwayland disable
default_border none
default_floating_border none
focus_follows_mouse no
mouse_warping none
floating_minimum_size 32 x 32
output HEADLESS-1 mode 1740x1060 position 0 0 scale 1
output HEADLESS-2 mode 3480x2120 position 1740 0 scale 2
workspace 1 output HEADLESS-1
workspace 2 output HEADLESS-2
for_window [shell="xdg_shell"] floating enable, border none
bindsym Mod1+F4 kill
workspace 1
''')
if os.environ['QA_MODE']=='refresh':
    cfg.write_text(cfg.read_text().replace('x1060 position','x1060@60Hz position').replace('x2120 position','x2120@60Hz position'))
os.environ.update(WLR_BACKENDS='headless',WLR_HEADLESS_OUTPUTS='2',WLR_RENDERER='pixman',WLR_LIBINPUT_NO_DEVICES='1',WLR_NO_HARDWARE_CURSORS='1')
with (root/'sway.log').open('xb') as log:
    wm=sp.Popen(['sway','--config',cfg],stdout=log,stderr=sp.STDOUT)
    try:
        for _ in range(100):
            socks=[f for f in runtime.glob('wayland-*') if f.is_socket()]
            ipc=[f for f in runtime.glob('sway-ipc.*.sock') if f.is_socket()]
            if wm.poll() is not None:raise RuntimeError((root/'sway.log').read_text()[-1500:])
            if len(socks)==len(ipc)==1:break
            time.sleep(.1)
        os.environ.update(WAYLAND_DISPLAY=socks[0].name,SWAYSOCK=str(ipc[0]))
        def outputs():return json.loads(sp.check_output(['swaymsg','-r','-t','get_outputs']))
        current=outputs()
        print([(o['name'],o['rect'],o['scale']) for o in current])
        assert {o['name']:o['scale'] for o in current}=={'HEADLESS-1':1,'HEADLESS-2':2}
        assert all((o['rect']['width'],o['rect']['height'])==(1740,1060) for o in current)
        (root/'outputs.jsonl').write_text(json.dumps(current)+'\n')
        sp.run(['swaymsg','workspace','1'],check=True)
        sp.run([sys.executable,'-u','-B','scripts/linux-dialogs.py'],check=True,timeout=520)
    finally:
        if wm.poll() is None:wm.terminate()
        wm.wait(timeout=10)
