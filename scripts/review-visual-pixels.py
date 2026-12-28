"""Check the demo sky at 4.1 s and the split-pane pixels in visual-pages.py output. Requires Pillow."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path

from PIL import Image


def read(path):
    return json.loads(path.read_bytes())


def sky(elements, counts, baseline):
    # Project the eight demo angles from demo.rs independently of the view.
    canvas, = [e for e in elements if e.get('key') == 'sky-canvas']
    x, y, size, height = canvas['rect']
    assert size == height
    markers = {}
    for lane, prn in enumerate([3, 7, 11, 16, 19, 22, 26, 31]):
        phase = lane * .71
        az = math.radians(18 + lane * 47.9 + 7 * math.sin(4.1 * .34 + phase))
        el = 13 + lane * 23 % 71 + 3 * math.cos(4.1 * .42 + phase)
        radius = (size / 2 - 19) * (90 - el) / 90
        markers[f'G{prn:02}'] = (x + size / 2 + radius * math.sin(az), y + size / 2 - radius * math.cos(az))
    parent = canvas['path'].rpartition('/')[0]
    labels = [e for e in elements if e.get('text') and e['path'].rpartition('/')[0] == parent]
    assert len(labels) == 14
    assert {e['text'] for e in labels} == markers.keys() | {'N', 'E', 'S', 'W', '30°', '60°'}
    hits, touches = 0, 0
    for index, label in enumerate(labels):
        left, top, w, h = label['rect']
        assert h == 15
        for other in labels[:index]:
            u, v, a, b = other['rect']
            dx = min(left + w, u + a) - max(left, u)
            dy = min(top + h, v + b) - max(top, v)
            hits += dx > .1 and dy > .1
        for prn, (cx, cy) in markers.items():
            distance = math.hypot(max(left - cx, cx - left - w, 0), max(top - cy, cy - top - h, 0))
            touches += distance < (9.6 if prn == 'G16' else 4.4) - .1
    if not baseline:
        assert not hits and not touches, (hits, touches)
    prefix = 'before_' if baseline else 'after_'
    counts[prefix + 'sky_plots'] += 1
    counts[prefix + 'label_overlaps'] += hits
    counts[prefix + 'marker_contacts'] += touches


def luminance(rgb):
    def linear(channel):
        c = channel / 255
        return c / 12.92 if c <= .04045 else ((c + .055) / 1.055) ** 2.4

    return sum(linear(c) * w for c, w in zip(rgb, (.2126, .7152, .0722)))


def crop(image, rect, scale):
    x, y, w, h = rect
    return image.crop(tuple(round(v * scale) for v in (x, y, x + w, y + h)))


def pixels(image, rect, scale):
    region = crop(image, rect, scale)
    assert region.getcolors(15) is None
    return region.size, hashlib.sha256(region.tobytes()).hexdigest()


def split(folder, main, counts, ratios):
    result = read(folder / 'summary.json')
    assert all(main[k] == result[k] for k in ('run', 'binary', 'percent')) and len(result['cases']) == 12
    for pair in ['Graphite-Light', 'Graphite-Dark', 'ClassicBlue-Light', 'ClassicBlue-Dark']:
        charts, tables = [], []
        for stage in ['first', 'wheel', 'back']:
            case = folder / f'{pair}-{stage}'
            tree = read(case / 'tree.json')
            scale = tree['scale']
            assert 100 * scale == main['percent'] and not tree['warnings']
            elements = tree['elements']
            keys = {e['key']: e for e in elements if e.get('key')}
            assert keys['tracking-single-prn-value']['text'] == 'G31' and keys['inspector-prn']['text'] == 'G16'
            assert keys['cursor-time']['text'] == 'T + 4.100 s'
            x, y, w, h = keys['right-satellite-table-scroll']['rect']
            last, _, width, _ = keys['sat-sort-SEEN %']['rect']
            assert (last + width <= x + w + .5) == (stage == 'wheel')
            assert (keys['sat-sort-PRN']['rect'][0] >= x - .5) == (stage != 'wheel')
            with Image.open(case / 'screen.png') as source:
                image = source.convert('RGB')
            charts.append(pixels(image, keys['tracking-single-canvas']['rect'], scale))
            tables.append(pixels(image, (x + 2, y + 2, w - 4, h - 5), scale))
            if stage == 'wheel':
                continue
            for prn in ['G03', 'G07', 'G16']:
                row = 'sat-' + prn.lower()
                x, y, _, height = keys[row]['rect']
                label, = [e for e in elements if e.get('text') == prn and '/' + row + '/' in e['path']]
                if prn == 'G16':
                    assert label['color'] == keys['inspector-prn']['color']
                ink = bytes.fromhex(label['color'][1:7])
                area = crop(image, (x + 2, y + 2, 55, height - 4), scale)
                _, background = max(area.getcolors(area.width * area.height))
                lo, hi = sorted([luminance(ink), luminance(background)])
                ratio = (hi + .05) / (lo + .05)
                assert ratio >= 4.5, (case, prn, ratio)
                ratios[pair + '-' + prn].append(round(ratio, 4))
        assert len(set(charts)) == 1 and tables[0] != tables[1] and tables[0] == tables[2], (folder, pair)
        counts['chart_matches'] += 2
        counts['wheel_returns'] += 1


def review(before, after):
    counts = Counter()
    ratios = defaultdict(list)
    for folder in sorted(p for p in after.glob('visual-*') if p.is_dir()):
        ref = before / folder.name
        a, b = [read(p / 'summary.json') for p in (ref, folder)]
        assert all(a[k] == b[k] for k in ('platform', 'run', 'percent'))
        assert a['cases'].keys() == b['cases'].keys() and len(b['cases']) == 192
        for name in b['cases']:
            tree = read(folder / name / 'tree.json')
            if name.endswith('-overview'):
                sky(read(ref / name / 'tree.json')['elements'], counts, True)
                sky(tree['elements'], counts, False)
            target = '#9c3a10ff' if '-light-' in name else '#eaa48cff'
            for item in tree['elements']:
                if item.get('text') == 'G16':
                    assert item['color'] == target, (folder, name, item['path'])
                    counts['g16_labels'] += 1
        split(folder / 'split', b, counts, ratios)
        print(folder.name, 'passed', flush=True)
    assert counts['after_sky_plots'] and counts['g16_labels'] and ratios
    print('Total', json.dumps(counts, sort_keys=True))
    print('Minimum ratios', json.dumps({k: min(v) for k, v in ratios.items()}, sort_keys=True))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('before', type=Path)
    parser.add_argument('after', type=Path)
    args = parser.parse_args()
    review(args.before, args.after)
