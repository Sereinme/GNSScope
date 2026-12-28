"""Audit a visual-pages.py matrix or the extracted artifact without launching the desktop."""
import argparse
import json
from collections import Counter
from pathlib import Path


def read(path):
    return json.loads(path.read_bytes())


def descendants(node):
    yield node
    for child in node.get('children', []):
        yield from descendants(child)


def draft(elements, controls, accessible, counts):
    dock = controls['configuration-dock']['rect']
    assert dock[2] == 250
    assert 'disabled' in accessible['start-analysis']['states']
    for key, height, radius in [('start-analysis', 32, 6), ('signal-selector', 28, 8),
                                ('week-source', 24, 6), ('l5-policy', 24, 6), ('l2c-cm-diagnostic', 24, 6)]:
        if key in controls:
            item = controls[key]
            assert (item['rect'][3], item['radius']) == (height, radius), key
            counts[key] += 1
    for item in elements:
        if '/config-row-' not in item['path']:
            continue
        x, y, w, h = item['rect']
        if item['role'] == 'textbox':
            key = item['key']
            label = item['label']
            assert label and accessible[key]['role'] == 'text-input' and accessible[key]['name'] == label
            assert item['focusable'] and not item['inert'] and item['help'] == item['description']
            assert [x - dock[0], w, h, item['radius']] == [120, 76, 28, 6], (key, item['rect'])
            assert controls[key.replace('config-', 'config-row-', 1)]['rect'][1] == y
            if key in ('config-min-cn0', 'config-range-cn0'):
                assert label.endswith('(dB-Hz)') and 'C/N0' not in label
                counts['cn0-labels'] += 1
            counts['inputs'] += 1
        elif item.get('text') and not item.get('key'):
            unit = w == 35
            assert h == 16 and not item.get('textCut') and item['textStyle']['size'] == (11.5 if unit else 12)
            assert (x - dock[0], w) == ((199, 35) if unit else (16, 101)), (item['text'], item['rect'])
            assert 'dBHz' not in item['text'] and 'C/N0' not in item['text']
            counts['units' if unit else 'labels'] += 1
            if item['text'] == 'dB-Hz':
                counts['cn0-units'] += 1


def review(folder):
    main = read(folder / 'summary.json')
    counts = Counter()
    for section, number in [('', 192), ('extra', 36), ('split', 12)]:
        data = read(folder / section / 'summary.json')
        assert not data.get('errors') and len(data['cases']) == number
        assert all(main[k] == data[k] for k in ('run', 'percent', 'binary'))
        for name in data['cases']:
            path = folder / section / name
            tree = read(path / 'tree.json')
            assert tree['scale'] * 100 == main['percent'] and not tree['warnings'], path
            elements = tree['elements']
            assert not any(e.get('textCut') for e in elements), path
            nodes = list(descendants(tree['accessibility']))
            controls = {e['key']: e for e in elements if e.get('key')}
            accessible = {e['key']: e for e in nodes if e.get('key')}
            counts[(section or 'main') + '-elements'] += len(elements)
            counts[(section or 'main') + '-nodes'] += len(nodes)
            counts['cases'] += 1
            if section == 'extra' and '-250-' in name:
                draft(elements, controls, accessible, counts)
            if '-view-' in name or (section and '-250-' not in name):
                assert controls['cursor-time']['text'] == 'T + 4.100 s', path
            if not section:
                assert not data['cases'][name]['cuts']
                tab = name.split('-', 3)[3]
                assert 'selected' in accessible[tab]['states'], path
                if tab == 'view-compare':
                    labels = [e['text'] for e in elements if e.get('text') and any(
                        f'/compare-run-{side}/' in e['path'] for side in ('reference', 'current'))]
                    source = '卫星与定位示例 · 模拟观测量' if name.startswith('zh-') else 'Satellite & PVT demo · Simulated observations'
                    assert labels == ['A', '#1 · ' + source, 'B', '#1 · ' + source], path
            for key, button in controls.items():
                if not key.endswith(('-table-prev', '-table-next')):
                    continue
                node = accessible[key]
                assert button['rect'][2:] == [28, 28] and button['radius'] == 6 and button['help']
                assert node['role'] == 'button' and node['name'] == button['label']
                assert ('disabled' in node.get('states', [])) == button['inert'] == (not button['focusable'])
                assert button['inert'] == (key.endswith('-next') if name.endswith(('-next', '-wheel')) else key.endswith('-prev')), path
                counts[(section or 'main') + '-buttons'] += 1
    assert counts['inputs'] == counts['labels'] == 448
    assert counts['cn0-units'] == counts['cn0-labels'] == 28
    assert counts['signal-selector'] == counts['start-analysis'] == 20
    assert counts['week-source'] == counts['l5-policy'] == counts['l2c-cm-diagnostic'] == 4
    assert counts['main-buttons'] == 96 and counts['extra-buttons'] == 32 and counts['split-buttons'] == 24
    return counts


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folders', type=Path, nargs='+')
    args = parser.parse_args()
    total = Counter()
    for folder in args.folders:
        result = review(folder)
        print(folder.name, json.dumps(result, sort_keys=True), flush=True)
        total.update(result)
    print('Total', json.dumps(total, sort_keys=True))
