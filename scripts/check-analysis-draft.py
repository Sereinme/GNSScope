"""Exercise recording selection, signal availability and unsent drafts in private Rune libraries."""
import argparse
from importlib import import_module
from pathlib import Path

from qa_common import LABSAT, digest, fresh_directory, require, save

ui = import_module('check-l5-workbench')
L1, L2, L5 = [LABSAT / f'File_{name}.dat' for name in ('L1C(A)', 'L2C', 'L5')]
WIDE = (1568, 900)
SIZES = [(540, 520), (1079, 700), (1080, 700), (1081, 700), WIDE]


def drop(path):
    return dict(drop_files=dict(paths=[str(path)], at=[360, 285]))


def key(name, cmd=False):
    return dict(type='key', name=name, cmd=cmd)


def accessible(node):
    if isinstance(node, list):
        for item in node:
            yield from accessible(item)
    else:
        yield node
        yield from accessible(node.get('children', []))


def inside(item, box):
    x, y, w, h = item['rect']
    a, b, width, height = box['rect']
    return a-1 <= x < x+w <= a+width+1 and b-1 <= y < y+h <= b+height+1


def verify(tree, recording, zh):
    s = ui.screen(tree)
    picker = 'open-iq' if recording or tree['viewport'][0] < 1080 else 'choose-data'
    expected = ('Change file…', '更换文件…') if recording else ('Choose recording…', '选择录制文件…')
    buttons = {picker: expected[zh]}
    if recording:
        buttons['clear-draft'] = ('Clear draft', '清空草稿')[zh]
        require(s['draft-source']['text'] == recording.name, 'Stale filename')
    for name, text in buttons.items():
        control = s[name]
        require(control['role'] == 'button' and control['focusable'] and control['label'] == text
                and inside(control, s['workbench']) and any(
                    e['path'].startswith(control['path']+'/') and e.get('text') == text
                    and not e.get('textCut') and inside(e, control) for e in tree['elements']), name)
    require(s['start-analysis']['focusable'] == bool(recording), 'Unexpected launch availability')
    if recording in (L2, L5):
        row = s['signal-readout']
        title = 'GPS-L2C' if recording == L2 else 'GPS-L5'
        require('signal-selector' not in s and not row['focusable'] and row['help'] == row['description']
                and 'INI' in row['description'] and inside(row, s['draft-scroll']), 'Single-signal selector')
        nodes = [e for e in accessible(tree['accessibility']) if e.get('key') == 'signal-readout']
        require(len(nodes) == 1 and not {'click', 'focus'} & set(nodes[0].get('actions', []))
                and any(e.get('name') == title for e in accessible(nodes)), 'Interactive or unnamed band')
        require(('l2c-mode' in s) == (recording == L2), 'L2C mode availability')
        if recording == L5:
            ui.check_policy(tree, 'strict', zh=zh, editing=True)
    else:
        keys = ['signal-l1ca', 'signal-l1c'] + ([] if recording else ['signal-l2c', 'signal-l5', 'signal-b1i'])
        group = s['signal-selector']
        require(group['role'] == 'radiogroup' and inside(group, s['draft-scroll'])
                and 'signal-readout' not in s, 'Missing signal choice')
        require([e['key'] for e in tree['elements'] if e['path'].startswith(group['path'] + '/')
                 and e.get('role') == 'radio'] == keys, 'Unexpected band options')
        for k in keys:
            require(s[k]['focusable'] and inside(s[k], group), k)
        left, _, width, _ = group['rect']
        right = sum(s[keys[-1]]['rect'][::2])
        require(0 <= s[keys[0]]['rect'][0]-left <= 3 and 0 <= left+width-right <= 3, 'Trailing radio fill')


def examples(app, baseline):
    # Same nine drop/layout and five dialog scenarios as the 0.8.8 reproduction.
    start = ['new-analysis']
    pair = [*start, drop(L2)]
    open_two = [*start, 'choose-data', ui.dialog(L2)]
    cases = {'blank': (start, None), 'l2c': (pair, L2), 'l5': ([*start, drop(L5)], L5),
             'l1': ([*start, drop(L1)], L1), 'replace': ([*pair, drop(L1)], L1),
             'new-again': ([*pair, *start], None), 'mode': ([*pair, 'l2c-cm-diagnostic'], L2),
             'reset': ([*pair, 'preset-recording'], L2), 'narrow': (['nav-runs', *pair], L2),
             'picker-again': ([*open_two, *start], None), 'picker-reset': ([*open_two, 'preset-recording'], L2),
             'picker-to-l1': ([*open_two, 'open-iq', ui.dialog(L1)], L1),
             'picker-to-l5': ([*open_two, 'open-iq', ui.dialog(L5)], L5),
             'picker-back': ([*open_two, 'open-iq', ui.dialog(L1), *start], None)}
    for name, (actions, recording) in cases.items():
        tree = app.run(name, actions, size=SIZES[0] if name == 'narrow' else WIDE)['final']
        s = ui.screen(tree)
        if baseline:
            if name in ('picker-again', 'new-again', 'picker-back'):
                require(s['draft-source']['text'] == (L1 if name == 'picker-back' else L2).name, 'Old binding')
            if recording in (L2, L5):
                require(s['signal-selector']['rect'][2] > 4*s['signal-'+('l2c' if recording == L2 else 'l5')]['rect'][2], name)
            continue
        verify(tree, recording, True)
        if name in ('picker-again', 'new-again', 'picker-back'):
            require(s['unfinished-name']['text'] == (L1 if name == 'picker-back' else L2).name
                    and 'draft-filename' not in s and 'resume-draft' in s, name)
        if name == 'mode':
            require('cm-configuration' in s and 'l2c-cm-diagnostic-selection' in s, name)


def edits(app):
    cancel = dict(type='file-dialog-cancel')
    def command(title):
        return ['commands', dict(type='type', text=title, every=.005), key('Enter')]

    palette = app.run('commands', [drop(L1), *command('Open recording'), cancel, ui.shot('cancel'),
                      *command('New analysis')], size=WIDE)
    verify(palette['cancel'], L1, False)
    require(ui.screen(palette['cancel'])['commands']['focused'], 'Palette cancel lost focus')
    verify(palette['final'], None, False)
    require(ui.screen(palette['final'])['unfinished-name']['text'] == L1.name, 'Palette lost draft')
    shots = app.run('keyboard', [key('n', True), key('o', True), ui.dialog(L2), 'l2c-cm-diagnostic',
                    'open-iq', cancel, ui.shot('cancel'), key('n', True), ui.shot('empty'), 'resume-draft',
                    ui.shot('resumed'), 'clear-draft', ui.shot('confirm'), key('Escape'), ui.shot('kept'),
                    'clear-draft', 'clear-draft-confirm'], size=WIDE)
    for name in ('cancel', 'resumed', 'kept'):
        s = ui.screen(shots[name])
        require(s['draft-source']['text'] == L2.name and 'cm-configuration' in s
                and s['clear-draft' if name == 'kept' else 'open-iq']['focused'], name)
    require(ui.screen(shots['confirm'])['clear-draft-cancel']['focused']
            and ui.screen(shots['confirm'])['open-iq']['inert'], 'Unsafe clear confirmation')
    for name in ('empty', 'final'):
        verify(shots[name], None, False)
        require(('resume-draft' in ui.screen(shots[name])) == (name == 'empty'), name)
    path = app.root/'conflict'/'preset.json'
    shots = app.run('conflict', ['new-analysis', drop(L5), 'save-settings', ui.dialog(path),
                    'open-iq', ui.dialog(L2), 'load-settings', ui.dialog(path), ui.shot('blocked'),
                    'preset-recording', ui.shot('reset'), 'nav-config', ui.shot('collapsed'),
                    'open-iq', ui.dialog(L1), 'nav-config'], size=WIDE)
    blocked = ui.screen(shots['blocked'])
    require('draft-error' in blocked and not blocked['start-analysis']['focusable'], 'Mismatched preset launched')
    verify(shots['reset'], L2, False)
    require({'launch-file', 'open-iq', 'clear-draft'} <= ui.screen(shots['collapsed']).keys(), 'Hidden file actions')
    verify(shots['final'], L1, False)


def check(binary, root, baseline=False):
    report = dict(binary=digest(binary))
    app = ui.Desktop(root, binary, report)
    for lang in ('zh', 'en'):
        for theme in ('light', 'dark'):
            name = f'{lang}-{theme}'
            app.run(name, ['language-'+lang, 'settings-appearance', 'scheme-'+theme], settings=True)
            if name == 'zh-light':
                examples(app, baseline)
            for size in SIZES:
                width = size[0]
                start = ['nav-runs', 'new-analysis'] if width < 1080 else ['new-analysis']
                shots = app.run(f'{name}-{width}', [*start, ui.shot('blank'), drop(L1), ui.shot('l1'),
                                drop(L5), ui.shot('l5'), drop(L2)], size=size)
                require(ui.screen(shots['final'])['workbench']['fill'] ==
                        ('#f2f2f4ff' if theme == 'light' else '#111214ff'), name)
                if not baseline:
                    for stage, path in [('blank', None), ('l1', L1), ('l5', L5), ('final', L2)]:
                        verify(shots[stage], path, lang == 'zh')
    if not baseline:
        edits(app)
    require(ui.table(app.db) == {}, 'Draft operations created run history')
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--previous', type=Path, help='Optional 0.8.8 reproduction binary')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out = fresh_directory(args.out)
    results = {}
    if args.previous:
        results['before'] = check(args.previous.resolve(strict=True), out/'before', True)
    results['after'] = check(args.binary.resolve(strict=True), out/'after')
    save(out/'summary.json', dict(passed=True, **results))
