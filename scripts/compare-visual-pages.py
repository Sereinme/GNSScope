"""Compare two visual-pages runs on the same host, including scrolled-off rows."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path


PAGES = {
    'overview': ('satellite', 7),
    'tracking': ('tracking', 9),
    'navigation': ('navigation', 10),
    'observations': ('satellite', 10),
    'compare': ('compare', 13),
}


def read(path):
    return json.loads(path.read_bytes())


def table(path, key, columns, counts, *, baseline=False):
    elements = read(path / 'tree.json')['elements']
    controls = {e['key']: e for e in elements if e.get('key')}
    assert controls['cursor-time']['text'] == 'T + 4.100 s', path
    body = controls[key]
    children = defaultdict(list)
    for item in elements:
        children[item['path'].rpartition('/')[0]].append(item)
    rows = children[body['path']]
    assert len(rows) == (4 if key == 'compare-table' else 9), path
    header = children[rows[0]['path']]
    assert len(header) == columns, path
    texts = [e for e in elements if e.get('text') and e['path'].startswith(body['path'] + '/')]
    labels = [e['text'] for e in texts]
    assert len(labels) == columns * len(rows), path
    frame, = [e for e in elements if e['path'] == body['path'].rpartition('/')[0]]
    x, _, width, _ = frame['rect']
    partial = [item['text'] for item in texts for left, _, w, _ in [item['rect']]
               if left < x + width - 0.5 and left + w > x + width + 0.5]
    if baseline:
        if partial:
            counts['before_partial_' + key] += 1
        return labels, set()
    assert not partial and frame == controls[key + '-scroll'], (path, partial)
    overflow = body['rect'][2] > width + 0.5
    for suffix in ('-prev', '-next'):
        assert (key + suffix in controls) == overflow, (path, key)
    visible = set()
    for i, cell in enumerate(header):
        left, _, size, _ = cell['rect']
        if left + size > x + 0.5 and left < x + width - 0.5:
            assert left >= x - 0.5 and left + size <= x + width + 0.5, (path, i, cell['rect'])
            visible.add(i)
    for row in rows[1:]:
        cells = children[row['path']]
        assert len(cells) == columns, (path, row['key'])
        for head, cell in zip(header, cells):
            for k in (0, 2):
                assert abs(head['rect'][k] - cell['rect'][k]) <= 0.05, (path, head['rect'], cell['rect'])
            counts['aligned_cells'] += 1
    counts['tables'] += 1
    counts['overflow'] += overflow
    counts['matching_strings'] += len(labels)
    return labels, visible


def compare(before, after):
    a = read(before / 'summary.json')
    b = read(after / 'summary.json')
    assert all(a[k] == b[k] for k in ('platform', 'run', 'percent'))
    assert a['cases'].keys() == b['cases'].keys() and len(b['cases']) == 192
    counts = Counter()
    for case in b['cases']:
        page = case.split('-')[-1]
        if page not in PAGES:
            continue
        name, columns = PAGES[page]
        key = name + '-table'
        original, _ = table(before / case, key, columns, counts, baseline=True)
        current, first = table(after / case, key, columns, counts)
        assert original == current, (case, [(x, y) for x, y in zip(original, current) if x != y])
        assert 0 in first
        extra = after / 'extra'
        prefix = case.split('-view-')[0] + '-' + key
        if page == 'overview' or not (extra / (prefix + '-next')).exists():
            continue
        last, shown = table(extra / (prefix + '-next'), key, columns, counts)
        returned, left = table(extra / (prefix + '-prev'), key, columns, counts)
        assert current == last == returned and left == first
        assert columns - 1 in shown and left | shown == set(range(columns)), case
        counts['round_trips'] += 1
    assert counts['round_trips'] == 8 and counts['tables'] == 116, (after, counts)
    return counts


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('before', type=Path)
    parser.add_argument('after', type=Path)
    args = parser.parse_args()
    total = Counter()
    for folder in sorted(p for p in args.after.glob('visual-*') if p.is_dir()):
        result = compare(args.before / folder.name, folder)
        print(folder.name, json.dumps(result, sort_keys=True), flush=True)
        total.update(result)
    assert total
    print('Total', json.dumps(total, sort_keys=True))
