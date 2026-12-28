"""Smoke-test the native workbench against isolated libraries."""
import argparse
from contextlib import closing, nullcontext
import csv
import json
import math
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile

from qa_common import ROOT, checkpointed, choice_surface, fresh_directory, legacy_update_controls

if not __debug__:
    raise SystemExit('Native QA requires assertions. Disable -O and PYTHONOPTIMIZE.')

BINARY = ROOT / 'artifacts/GNSScope Workbench.app/Contents/MacOS/GNSScope'

# --chrome places the native traffic lights at x=16..76 (pitch 23, width 14).
TRAFFIC_LIGHTS_RIGHT = 76.0
TOLERANCE = 1.5
SEAM_TOLERANCE = 1.1
COMPACT_WIDTH = 1080
MACOS = sys.platform == 'darwin'


def inside(element, width, height, name):
    x, y, w, h = element['rect']
    assert x >= 0 and y >= 0 and x + w <= width + TOLERANCE and y + h <= height + TOLERANCE, (name, element['key'])


def check_icon_controls(elements, name):
    """Check rendered descendants, not just the button's accessible name."""
    keys = {e['key']: e for e in elements if e.get('key')}
    icons = ('nav-runs', 'nav-config', 'nav-analysis', 'export', 'experiments-toggle', 'commands', 'focus-layout', 'open-settings', 'theme',
             'archive-find', 'archive-close-search', 'archive-filters', 'copy-config', 'rerun',
             'edit-copy', 'retry-analysis', 'events', 'reference-time',
             'preset-recording', 'cn0-prev', 'cn0-next',
             'first-epoch', 'prev-epoch', 'play', 'next-epoch', 'last-epoch', 'zoom-in', 'zoom-out',
             'runs-pause', 'cancel', 'resume-queue', 'prev-event', 'next-event', 'inspector-pin',
             'loss-review-compare', 'tracking-single-compare', 'tracking-single-zoom-in',
             'tracking-single-zoom-out', 'tracking-single-reset')
    text_paths = [e['path'] for e in elements if e.get('text')]
    table_tools = tuple(key for key in keys if key.endswith(('-table-prev', '-table-next')))
    for key in icons + table_tools:
        if key not in keys:
            continue
        e = keys[key]
        assert e['role'] == 'button' and e.get('label') and e.get('help'), (name, key)
        # Rune scales the presented rectangle during a press, keeping the hit target fixed.
        target = e.get('target', e['rect']) if e['scale'] < 1 else e['rect']
        assert min(target[2:]) >= 24, (name, key, target)
        assert not any(p == e['path'] or p.startswith(e['path'] + '/') for p in text_paths), (name, key)
    assert 'project-switch' not in keys, name
    for key in ('choose-data', 'open-iq', 'clear-draft', 'resume-draft'):
        if key in keys:
            button = keys[key]
            assert button['role'] == 'button' and button.get('label'), (name, key)
            assert any(e['path'].startswith(button['path'] + '/') and e.get('text') == button['label']
                       and not e.get('textCut') for e in elements), (name, key, button['label'])
    if 'new-analysis' in keys:
        key = 'new-analysis'
        action = keys[key]
        assert action['role'] == 'button' and action.get('label') and action.get('help'), (name, key)
        assert action['rect'][2] > 100 and action['rect'][3] == 28, (name, key, action['rect'])
        assert any(e['path'].startswith(action['path'] + '/') and e.get('text') == action['label']
                   for e in elements), (name, key, action['label'])


def check_titlebar(elements, name):
    """Keep the title and tools clear of each other and the platform window buttons."""
    keys = {e['key']: e for e in elements if e.get('key') in ('workbench', 'workbench-header')}
    header = keys['workbench-header']['path'] + '/'
    keys.update({e['key']: e for e in elements if e.get('key') and e['path'].startswith(header)})
    width, height = keys['workbench']['rect'][2:]
    bar, logo, commands = keys['workbench-titlebar'], keys['workbench-logo'], keys['commands']
    word = keys['workbench-name']
    assert word['text'] == 'GNSScope' and word['rect'][2] > 60 and not word.get('textCut'), name
    bar_h = bar['rect'][3]
    assert bar['rect'][1] == 0 and abs(bar_h - 44) <= TOLERANCE and abs(bar['rect'][2] - width) <= TOLERANCE, (name, bar['rect'])
    gear = keys['open-settings']
    assert gear['role'] == 'button' and gear['label'] in ('Settings…', '设置…'), name
    assert gear['rect'][0] >= commands['rect'][0] + commands['rect'][2] - TOLERANCE, name
    experiments = keys['experiments-toggle']
    # Background controls yield focus to Rune menus and modal dialogs.
    blocked = any(e.get('role') in {'menu', 'dialog', 'alertdialog'} and not e['inert']
                  for e in elements)
    assert experiments['inert'] == commands['inert'] == blocked, (name, experiments, commands)
    assert experiments['focusable'] == (not blocked), (name, experiments)
    assert experiments['label'] in (
        'Experiment comparison', 'Close experiment comparison', '实验对照', '关闭实验对照'), (name, experiments)
    assert experiments['label'] in experiments['help'], (name, experiments)
    for e in (logo, experiments, commands, gear):
        inside(e, width, bar_h, name)
        assert abs(e['rect'][1] + e['rect'][3] / 2 - bar_h / 2) <= TOLERANCE, (name, e['key'], 'not centred')
    assert logo['rect'][0] + logo['rect'][2] <= commands['rect'][0] + TOLERANCE, (name, 'logo overlaps commands')
    if MACOS:
        assert logo['rect'][0] >= TRAFFIC_LIGHTS_RIGHT, (name, 'logo under traffic lights')
    assert abs(keys['workbench-header']['rect'][3] - bar_h) <= TOLERANCE, name
    secondary = any(e.get('key') in ('runs-dock', 'configuration-dock', 'experiments-scroll')
                    for e in elements)
    assert ('nav-analysis' in keys) == (width < COMPACT_WIDTH and secondary), name
    assert {'nav-runs', 'nav-config'} <= keys.keys(), name
    assert not any((e.get('key') or '').startswith('run-tab') for e in elements), name
    current = [k for k in keys if k.startswith('current-run-')]
    assert len(current) <= 1 and keys['signal-heading']['rect'][2] > 0, name
    if current:
        assert keys[current[0]]['text'] == '#' + current[0].removeprefix('current-run-'), name
        assert keys['signal-heading']['help'] == keys['signal-heading']['text'], name
    assert 'split-analysis' not in keys, name
    if 'nav-analysis' in keys or any(e.get('key') in ('experiments-scroll', 'l2c-scroll', 'cm-scroll') for e in elements):
        assert not {'navigation-back', 'navigation-forward', 'export'} & keys.keys(), name
    if 'export' in keys:
        assert any(e.get('key') == 'observations-panel' for e in elements), name
    if width == 540:
        assert 'export' not in keys, name
    row = [keys[k] for k in ('workbench-logo', 'workbench-name', 'nav-runs', 'nav-analysis', *current, 'signal-heading',
                             'source-type', 'navigation-back', 'navigation-forward', 'export',
                             'experiments-toggle', 'commands', 'nav-config', 'focus-layout', 'open-settings') if k in keys]
    edge = next((e['rect'][0] for e in elements if e.get('key') == 'rune-caption'), width)
    for e in row:
        inside(e, edge, bar_h, name)
    if edge < 460:
        # Windows stacks the recording under the wordmark within the same drag band.
        assert keys['signal-heading']['rect'][1] >= word['rect'][1] + word['rect'][3] - TOLERANCE, name
        tools = [e for e in row if e['key'] not in (*current, 'signal-heading', 'source-type', 'workbench-name')]
        rows = [[tools[0], *[keys[k] for k in line if k in keys], *tools[1:]]
                for line in [('workbench-name', 'source-type'), (*current, 'signal-heading')]]
    else:
        rows = [row]
    for items in rows:
        for left, right in zip(items, items[1:]):
            assert left['rect'][0] + left['rect'][2] <= right['rect'][0] + TOLERANCE, (name, left['key'], right['key'])


def check_timeline(screen, name, start_ms, span_ms):
    x, y, w, h = screen['timeline-controls']['rect']
    right = x
    for key in ('first-epoch', 'prev-epoch', 'play', 'next-epoch', 'last-epoch', 'play-rate',
                'cursor-time', 'timeline-annotations', 'timeline-event-legend', 'follow', 'reference-time', 'metric', 'events',
                'zoom-out', 'zoom-level', 'zoom-in'):
        if key not in screen:
            continue
        left, top, width, height = screen[key]['rect']
        assert right <= left + TOLERANCE and left + width <= x + w + TOLERANCE, (name, key)
        assert y <= top + TOLERANCE and top + height <= y + h + TOLERANCE, (name, key)
        right = left + width
    x, y, w, h = screen['timeline']['rect']
    labels = sorted((int(k[6:]), e) for k, e in screen.items() if k.startswith('ruler-'))
    assert len(labels) >= 2 and len({e['text'] for _, e in labels}) == len(labels), name
    # Compare displayed time and physical position against the actual recording window.
    for ms, element in labels:
        assert abs(float(element['text'].removesuffix(' s')) * 1000 - ms) < 0.01, (name, ms)
        left, top, width, _ = element['rect']
        tick = x + 7 + (w - 14) * (ms - start_ms) / span_ms
        assert y + h <= top and x <= left and left + width <= x + w + TOLERANCE, (name, ms)
        anchor = left if tick < x + width / 2 else left + width if tick > x + w - width / 2 else left + width / 2
        assert abs(tick - anchor) < TOLERANCE, (name, ms, tick, anchor)


def check_partitions(screen, name, *, modal=False):
    """Measure the fixed regions in logical points using the native tree."""
    def edges(key):
        x, y, w, h = screen[key]['rect']
        assert w > 0 and h > 0, (name, key, screen[key]['rect'])
        return x, y, x + w, y + h

    def meet(edge, actual, expected):
        assert abs(actual - expected) <= SEAM_TOLERANCE, (name, edge, actual, expected)

    left, top, right, bottom = edges('workbench')
    hx, hy, hr, header_bottom = edges('workbench-header')
    sx, status_top, sr, sb = edges('status-strip')
    ax, ay, ar, analysis_bottom = edges('analysis-dock')
    tx, timeline_top, tr, tb = edges('timeline-panel')
    vx, vy, vr, _ = edges('analysis-views')
    assert not any(key.startswith('run-tab') for key in screen), name
    for edge, actual, expected in (
            ('header left', hx, left), ('header top', hy, top), ('header right', hr, right),
            ('status left', sx, left), ('status right', sr, right), ('status bottom', sb, bottom),
            ('analysis top', ay, header_bottom), ('analysis bottom', analysis_bottom, timeline_top),
            ('pages left', vx, ax), ('pages top', vy, header_bottom), ('pages right', vr, ar),
            ('timeline start', tx, ax), ('timeline right', tr, right), ('timeline bottom', tb, status_top)):
        meet(edge, actual, expected)

    grouped = 'analysis-tabs' in screen  # Releases through 0.8.4 used separate page buttons.
    tab_inset = edges('analysis-tabs' if grouped else 'view-overview')[0] - vx
    assert tab_inset > SEAM_TOLERANCE, (name, 'tab inset', tab_inset)
    if grouped:
        meet('first tab', edges('view-overview')[0] - vx, tab_inset + 2)
        meet('tab row', edges('view-compare')[1], edges('view-overview')[1])
    for key in ('timeline-controls', 'timeline'):
        x, _, r, _ = edges(key)
        meet(key + ' left inset', x - tx, tab_inset)
        meet(key + ' right inset', tr - r, tab_inset)

    bands = ('workbench-header', 'status-strip', 'analysis-views', 'timeline-panel')
    rule = screen['workbench-header']['borderColor']
    assert not rule.endswith('00'), (name, 'transparent partition rule')
    for key in bands:
        assert screen[key].get('borderColor') == rule, (name, key, screen[key].get('borderColor'), rule)
    fixed = [*bands, 'analysis-dock', 'timeline']
    for side, dock, grip, divider, outer, inner, end in (
            ('left', 'runs-dock', 'resize-runs', 'runs-divider', left, ax, status_top),
            ('right', 'configuration-dock', 'resize-configuration', 'configuration-divider', right, ar, timeline_top)):
        if right - left < COMPACT_WIDTH:
            assert not {dock, grip, divider} & screen.keys(), (name, side)
            meet(side + ' compact edge', inner, outer)
            continue

        fixed.append(dock)
        dx, dy, dr, db = edges(dock)
        gx, gy, gr, gb = edges(grip)
        dock_edge, seam, grip_edge = (dx, dr, gr) if side == 'left' else (dr, dx, gx)
        meet(side + ' window edge', dock_edge, outer)
        meet(dock + ' top', dy, header_bottom)
        meet(dock + ' bottom', db, end)
        meet(grip + ' seam', grip_edge, seam)
        meet(grip + ' top', gy, dy)
        meet(grip + ' bottom', gb, db)
        assert screen[grip]['inert'] == modal and gr - gx >= 4, (name, grip, screen[grip])

        # Count the painted rule and any gap together. The idle grip is transparent.
        seam_edges = [seam, inner]
        if divider in screen:
            line = screen[divider]
            lx, ly, lr, lb = edges(divider)
            meet(divider + ' top', ly, dy)
            meet(divider + ' bottom', lb, db)
            assert line['fill'] == rule, (name, divider, line)
            seam_edges.extend((lx, lr))
        assert max(seam_edges) - min(seam_edges) <= SEAM_TOLERANCE, (name, side, seam_edges)
        for key in (dock, grip):
            assert screen[key].get('borderColor', '#00000000').endswith('00'), (name, key, screen[key])
        assert screen[grip]['fill'].endswith('00'), (name, grip, screen[grip])

    for key in fixed:
        assert 0 <= screen[key]['radius'] <= SEAM_TOLERANCE, (name, key, screen[key]['radius'])


def selection(view, key):
    target, indicator = view[key], choice_surface(view, key)
    if indicator is target:
        assert target['fill'] != '#00000000', key
        return target
    assert indicator['inert'] and not indicator['focusable'] and not indicator.get('exiting'), key
    assert indicator['rect'] == target['rect'] and indicator['fill'] != '#00000000', key
    assert target['fill'] == '#00000000' and not target.get('shadows'), key
    return indicator


def check_analysis_sections(path, name, overview, scan, track, wide):
    """Measure the rendered rules, heading alignment and shared choice treatment."""
    def style(node):
        return node['rect'][3], node['radius'], node['fill'], node.get('borderColor')

    panels = ('sky-plot', 'enu-panel', 'pvt-panel', 'cn0-panel', 'satellites-panel')
    for view, key in ((overview, 'satellites-panel'), (scan, 'acquisition-explorer'),
                      (track, 'tracking-history-panel'), (track, 'tracking-channels')):
        if wide and key == 'tracking-channels':
            left, top, width, _ = view[key]['rect']
            x, y, w, _ = view['tracking-correlator']['rect']
            assert y == top and abs(x - left - width - 1) < TOLERANCE
            assert left == view['analysis-dock']['rect'][0]
            assert abs(x + w - left - view['analysis-dock']['rect'][2]) < TOLERANCE
            visible_in(view, 'correlator-plot', 'Tracking')
        else:
            assert view[key]['rect'][::2] == view['analysis-dock']['rect'][::2], (name, key)
        assert view[key]['radius'] == 0 and not view[key].get('borderColor'), (name, key)
        assert view[key]['fill'] == '#00000000', (name, key)
        assert view['cursor-time']['text'] == overview['cursor-time']['text'], (name, key)

    elements = json.loads((path / (name + '.tree.json')).read_bytes())['elements']
    headings = [e for e in elements if e['role'] == 'heading']
    for key in panels:
        node = overview[key]
        assert node['radius'] == 0 and not node.get('borderColor'), (name, key)
        title, = [e for e in headings if key in e['path'].split('/')]
        assert title['text'] and not title.get('textCut'), (name, key)
        assert title['rect'][0] == node['rect'][0] + 12 + 16 + 6, (name, key)

    x, _, width, _ = overview['analysis-dock']['rect']
    rules = [e['rect'] for e in elements if e['fill'] not in ('#00000000', overview['analysis-dock']['fill'])]
    order = ('sky-plot', 'pvt-panel', 'satellites-panel') if wide else panels
    for top, bottom in zip(order, order[1:]):
        edge = sum(overview[top]['rect'][1::2])
        assert overview[bottom]['rect'][1] == edge + 1 and [x, edge, width, 1] in rules, (name, bottom)
    if wide:
        for left, right in [('sky-plot', 'enu-panel'), ('pvt-panel', 'cn0-panel')]:
            start, y, w, h = overview[left]['rect']
            edge = start + w
            assert overview[right]['rect'] == [edge + 1, y, x + width - edge - 1, h], (name, right)
            assert [edge, y, 1, h] in rules, (name, left)
        visible_in(overview, 'sat-g22', 'Overview')
        visible_in(track, 'track-g31', 'Tracking')

    selected = style(selection(overview, 'cn0-mode-rows'))
    satellite = style(track['tracking-prn-group-g16'])
    assert selected[:2] == satellite[:2] == (24, 6) and selected[3] and satellite[3], name
    assert selected[3] != satellite[3] and selected[2] != overview['cn0-modes']['fill'], name
    for view, tab, key in [(overview, 'view-overview', 'cn0-mode-rows'),
                           (scan, 'view-acquisition', 'acquisition-view-2d'),
                           (track, 'view-tracking', 'tracking-metric-0')]:
        page, choice = selection(view, tab), selection(view, key)
        assert style(page) == style(choice) == selected, (name, tab, key, selected)
        assert view['analysis-tabs']['fill'] == overview['cn0-modes']['fill'], name
        shadow, = page['shadows']
        assert (shadow['y'], shadow['blur']) == (1, 2) and choice['shadows'] == [shadow], (name, tab)
        pages = [k for k, e in view.items() if e['role'] == 'tab' and '/analysis-tabs/' in e['path']]
        assert len(pages) == 8 and [k for k in pages if choice_surface(view, k)['fill'] == selected[2]] == [tab], name
        check_same_rects(overview, view, name, pages)


def check_same_rects(before, after, name, keys):
    for key in keys:
        first, second = before[key]['rect'], after[key]['rect']
        assert all(abs(a - b) <= 0.5 for a, b in zip(first, second)), (name, key, first, second)


def check_button_styles(render, name, library, size, settings, scan):
    """Compare live controls with the active page tab after moving off the target."""
    def show(case, *actions):
        leave = dict(t=0.55 * len(actions), type='move', key='workbench-logo')
        view = render(f'{name}-{case}', *actions, library=library, size=size, events=[leave])
        assert view['receiver-status']['text'] == scan['receiver-status']['text'], (name, case)
        if 'cursor-time' in view:
            assert view['cursor-time']['text'] == scan['cursor-time']['text'], (name, case)
        return view

    def raised(view, key, height=28, *, selected=True):
        button = view[key]
        assert button['focusable'] and not button['inert'], (name, key)
        assert button['rect'][3] == height, (name, key, button['rect'])
        reference = selection(scan, 'acquisition-scale-linear') if selected else scan['open-settings']
        if key + '-selection' in view:
            button = selection(view, key)
        for prop in ('fill', 'borderColor', 'radius', 'shadows'):
            assert button[prop] == reference[prop], (name, key, prop, button)

    def plain(view, key):
        button = view[key]
        assert key + '-selection' not in view, (name, key)
        assert button['fill'] == '#00000000' and not button.get('borderColor'), (name, key)
        assert not button.get('shadows'), (name, key)

    def group(view, key, *icons):
        bar = view[key]
        assert bar['fill'] == scan['analysis-tabs']['fill'] and bar['rect'][3] == 28, (name, key)
        for icon in icons:
            visible_in(view, icon, key)
            raised(view, icon, 24)
            assert view[icon]['rect'][1] == bar['rect'][1] + 2, (name, icon)

    gear = scan['open-settings']
    assert gear['fill'] != '#00000000' and gear['radius'] == 6, (name, gear)
    scale = selection(scan, 'acquisition-scale-linear')
    assert gear['borderColor'] == scale['borderColor'], name
    shadow, = gear['shadows']
    assert (shadow['y'], shadow['blur']) == (1, 2) and not shadow['color'].endswith('00'), name
    selected_shadow, = scale['shadows']
    assert int(shadow['color'][-2:], 16) < int(selected_shadow['color'][-2:], 16), name
    for buttons in [('experiments-toggle', 'commands', 'nav-config', 'open-settings'),
                    ('first-epoch', 'prev-epoch', 'play', 'next-epoch', 'last-epoch', 'play-rate'),
                    ('reference-time', 'metric', 'events', 'zoom-out', 'zoom-level', 'zoom-in')]:
        for first, second in zip(buttons, buttons[1:]):
            left, _, width, _ = scan[first]['rect']
            assert scan[second]['rect'][0] - left - width >= 1.95, (name, first, second)
    assert not gear.get('checked') and not gear.get('itemSelected'), name
    for key in ('open-settings', 'commands', 'experiments-toggle', 'acquisition-prn',
                'acquisition-export-grid', 'next-epoch', 'play-rate', 'zoom-in'):
        raised(scan, key, selected=False)
    raised(settings, 'settings-appearance', 32)
    plain(settings, 'settings-general')
    if settings['settings-reset']['focusable']:
        raised(settings, 'settings-reset', selected=False)
    group(scan, 'acquisition-zoom-tools', 'acquisition-zoom-peak')
    plain(scan, 'acquisition-go-peak')
    assert scan['zoom-out']['inert'] and not scan['zoom-out']['focusable'], name
    assert not scan['zoom-out'].get('shadows'), name
    reset = show('reset', 'view-acquisition', 'acquisition-reset')
    fixed = ('acquisition-scale-linear', 'acquisition-go-peak', 'acquisition-zoom-peak',
             'acquisition-reset', 'acquisition-heatmap', 'timeline-panel')
    check_same_rects(scan, reset, name, fixed)
    plain(reset, 'acquisition-zoom-peak')
    restored = show('zoom', 'view-acquisition', 'acquisition-reset', 'acquisition-zoom-peak')
    group(restored, 'acquisition-zoom-tools', 'acquisition-zoom-peak')
    check_same_rects(scan, restored, name, fixed)

    compact = scan['workbench']['rect'][2] < COMPACT_WIDTH
    open_dock = ('nav-config',) if compact else ()
    inspector = show('inspector', *open_dock, 'inspector-pin')
    config = show('config', *open_dock, 'inspector-pin', 'configuration-tab')
    check_same_rects(inspector, config, name, ('inspector-tabs', 'inspector-tab', 'configuration-tab', 'inspector-pin'))
    for view, active, inactive in ((inspector, 'inspector-tab', 'configuration-tab'),
                                   (config, 'configuration-tab', 'inspector-tab')):
        group(view, 'inspector-tabs', active)
        assert view['inspector-tabs']['role'] == 'tablist' and view[active]['role'] == 'tab', name
        assert view[active]['itemSelected'], name
        plain(view, inactive)
        raised(view, 'nav-config')
        raised(view, 'inspector-pin')
        if not compact:
            raised(view, 'nav-runs')
    track = show('plot-tools', 'view-tracking', 'tracking-history-box-zoom', 'tracking-history-axis', 'reference-time')
    visible_in(track, 'tracking-history-tick-0', 'Tracking')
    visible_in(track, 'tracking-history-unit', 'Tracking')
    group(track, 'tracking-history-zoom-tools', 'tracking-history-box-zoom', 'tracking-history-axis')
    for key in ('tracking-history-mark-a', 'tracking-history-mark-b', 'tracking-history-expand'):
        raised(track, key, selected=False)
    for key in ('tracking-history-y-min', 'tracking-history-y-max'):
        assert track[key]['borderColor'] == gear['borderColor'] and track[key]['radius'] == gear['radius'], (name, key)
        assert not track[key].get('shadows'), (name, key)
    raised(track, 'reference-time')
    spectrum = show('spectrum-tools', 'view-iq', 'spectrum-waterfall', 'spectrum-peak', 'spectrum-export')
    group(spectrum, 'spectrum-history-tools', 'spectrum-waterfall', 'spectrum-peak')
    raised(spectrum, 'spectrum-export')
    for key in ('paper-svg', 'paper-pdf', 'paper-png', 'paper-csv', 'paper-json'):
        raised(spectrum, key, selected=False)


def check_settings_motion(render, name, library, size, before):
    """Exercise the actual title-bar gear in both themes, including the narrow target."""
    key = 'open-settings'
    idle = before[key]
    events = [dict(t=t, type=kind, key=target) for t, kind, target in (
        (.3, 'move', key), (.5, 'down', key), (.7, 'up', key), (.8, 'move', 'workbench-logo'))]
    for phase, at in [('hover', .46), ('held', .6), ('rest', 1.2)]:
        screen = render(f'{name}-gear-{phase}', library=library, size=size, scale=2,
                        events=[e for e in events if e['t'] <= at], capture_at=at)
        check_same_rects(before, screen, name, ('commands', 'nav-config', 'analysis-tabs', 'timeline-panel'))
        assert screen['cursor-time']['text'] == before['cursor-time']['text'], name
        gear = screen[key]
        assert gear.get('target', gear['rect']) == idle['rect'], (name, phase, gear)
        assert gear.get('hover', 0) == (phase != 'rest'), (name, phase, gear)
        assert gear.get('press', 0) == (phase == 'held'), (name, phase, gear)
        assert abs(gear['scale'] - (.90 if phase == 'held' else 1)) < .001, (name, phase, gear)
        for axis in (0, 1):
            start, extent = idle['rect'][axis::2]
            position, length = gear['rect'][axis::2]
            assert abs(length - extent * gear['scale']) < .05, (name, phase, gear)
            assert abs(position + length / 2 - start - extent / 2) < .05, (name, phase, gear)
        if phase == 'rest':
            for prop in ('fill', 'borderColor', 'shadows', 'rect', 'label'):
                assert gear[prop] == idle[prop], (name, prop, gear)


def check_page_motion(render, name, library, size, before, sliding):
    """Sample the page and menu during release and after the trigger recovers."""
    for action, surface, fixed in [('view-tracking', 'Tracking', 'tracking-history'),
                                   ('acquisition-prn', 'acquisition-prn-picker', 'acquisition-heatmap')]:
        events = [dict(t=t, type=kind, key=action) for t, kind in
                  [(1., 'move'), (1.3, 'down'), (1.5, 'up')]]
        early, late = [render(f'{name}-{surface}-{ms}', 'view-acquisition', library=library,
                              size=size, events=events, capture_at=1.5 + ms / 1000)
                       for ms in (17, 350)]
        assert 0 < early[surface]['opacity'] < late[surface]['opacity'] == 1, (name, surface)
        check_same_rects(early, late, name, (surface, fixed, 'timeline-panel'))
        if sliding and action == 'view-tracking':
            previous = 'view-acquisition'
            moving = early[action + '-selection']
            landed = selection(late, action)
            assert early[previous]['rect'][0] < moving['rect'][0] < landed['rect'][0], name
            assert moving['opacity'] == 1 and moving['inert'], name
            assert previous + '-selection' not in early, name
            assert early[action].get('target', early[action]['rect']) == late[action]['rect'], name
            check_same_rects(early, late, name, ('analysis-tabs', previous, 'view-navigation'))
        for frame in (early, late):
            assert frame['cursor-time']['text'] == before['cursor-time']['text'], (name, surface)
            assert frame['receiver-status']['text'] == before['receiver-status']['text'], name


def write_dense_overview(path, count=32):
    """Make a new simulated replay. Extra locks have C/N₀ only, without geometry or PVT use."""
    with closing(sqlite3.connect(path / 'demo.sqlite3')) as db:
        source, settings, saved = db.execute('SELECT source, settings, snapshot FROM analysis_runs').fetchone()
    run = json.loads(saved)
    for i, epoch in enumerate(run['epochs']):
        satellites = epoch['telemetry']['satellites']
        present = {sat['prn'] for sat in satellites}
        assert len(present) <= count <= 32
        extra = sorted(set(range(1, 33)) - present)[:count - len(present)]
        for prn in extra:
            level = 31 + prn % 15 + 2 * math.sin(i / 13 + prn)
            satellites.append(dict(prn=prn, channel='Healthy', cn0=level, doppler=None,
                                   pseudorange=None, angles=None))
        satellites.sort(key=lambda sat: sat['prn'])
    write_event_replay(path, f'dense-{count}', (source, settings, run['samples'], run['scans'], 0, json.dumps(run)))


def check_overview_history(render, path):
    write_dense_overview(path)
    fixed = ('pvt-panel', 'cn0-panel', 'cn0-modes', 'satellites-panel', 'timeline-panel')
    for size in ('1269x900', '1568x900'):
        baseline = render('history-eight-' + size, 'view-overview', library='demo', size=size)
        assert baseline['cn0-panel']['rect'][3] == baseline['pvt-panel']['rect'][3] == 243, size
        for mode in ('rows', 'bars', 'overlay'):
            name = f'history-{mode}-{size}'
            steps = ('view-overview', 'cn0-mode-' + mode)
            first = render(name, *steps, library='dense-32', size=size)
            check_same_rects(baseline, first, name, ('pvt-panel', 'cn0-panel', 'cn0-modes', 'timeline-panel'))
            assert first['satellites-panel']['rect'][1] == baseline['satellites-panel']['rect'][1], name
            x, y, w, h = first['cn0-list-scroll']['rect']
            prefix = 'cn0-chip-' if mode == 'overlay' else 'cn0-label-'
            visible_in(first, prefix + 'g01', 'cn0-list-scroll')
            assert first[prefix + 'g32']['rect'][1] >= y + h, name
            events = [dict(t=1.5, type='scroll', x=x + w / 2, y=y + h / 2, dy=-1000),
                      dict(t=2.1, type='tap', key=prefix + 'g32'), dict(t=2.5, type='move', key='workbench-logo')]
            end = render(name + '-last', *steps, library='dense-32', size=size, events=events, capture_at=2.9)
            visible_in(end, prefix + 'g32', 'cn0-list-scroll')
            check_same_rects(first, end, name, fixed + ('cn0-axis', 'cn0-list-scroll'))
            assert end['cursor-time']['text'] == first['cursor-time']['text'], name
            assert end['inspector-prn']['text'] == 'G32', name
            assert end['sat-g32']['fill'] != first['sat-g32']['fill'], name
            assert first['cn0-prev']['opacity'] < first['cn0-next']['opacity'], name
            assert end['cn0-prev']['opacity'] > end['cn0-next']['opacity'], name
            if mode != 'bars':
                chart = 'cn0-overlay' if mode == 'overlay' else 'cn0-chart-g32'
                x, y, w, h = end[chart]['rect']
                drag = [dict(t=at, type=kind, x=x + w * fraction, y=y + h / 2) for at, kind, fraction in
                        [(3., 'down', 1 / 3), (3.2, 'move', .55), (3.4, 'up', .75)]]
                moved = render(name + '-seek', *steps, library='dense-32', size=size,
                               events=events + drag, capture_at=3.9)
                assert moved['cursor-time']['text'] == 'T + 9.000 s' and moved['inspector-prn']['text'] == 'G32'
                check_same_rects(end, moved, name, fixed + ('cn0-axis', prefix + 'g32', chart))
            sky = render(name + '-sky', *steps, 'sky-g31', library='dense-32', size=size)
            visible_in(sky, prefix + 'g31', 'cn0-list-scroll')
            assert sky['inspector-prn']['text'] == 'G31', name
            check_same_rects(first, sky, name, fixed + ('cn0-axis',))

    # Both panes contain identical PRN keys. A reveal on the right must leave
    # the left pane on its second page, even after changing the chart type.
    def pair(name, *actions):
        events = [dict(t=.4, type='key', name='\\', cmd=True), dict(t=.9, type='tap', key='view-overview')]
        for i, node in enumerate(actions):
            x, y, w, h = node['rect']
            events.append(dict(t=1.5 + i * .5, type='tap', x=x + w / 2, y=y + h / 2))
        screen = render(name, 'view-overview', library='dense-32', size='2200x900', events=events,
                        capture_at=1.7 + len(actions) * .5)
        assert screen['cursor-time']['text'] == 'T + 4.000 s'
        elements = json.loads((path / (name + '.tree.json')).read_bytes())['elements']
        return [{e['key']: e for e in elements if e.get('key') and scope in e['path'].split('/')}
                for scope in ('analysis-left', 'analysis-right')]

    left, right = pair('history-pair')
    paged, focused = pair('history-pair-focused', left['cn0-next'], right['sky-g31'], right['cn0-mode-overlay'])
    visible_in(paged, 'cn0-label-g10', 'cn0-list-scroll')
    visible_in(focused, 'cn0-chip-g31', 'right-cn0-list-scroll')
    assert paged['cn0-label-g01']['rect'][1] < left['cn0-list-scroll']['rect'][1]
    for before, after in [(left, paged), (right, focused)]:
        check_same_rects(before, after, 'history-pair', ('pvt-panel', 'cn0-panel', 'satellites-panel'))


def check_icon_motion(render, before):
    """Capture actual press frames without settling the animation first."""
    key = 'next-epoch'
    events = [dict(t=t, type=kind, key=key) for t, kind in
              ((.3, 'move'), (.5, 'down'), (.7, 'up'))]
    x, y, w, h = before[key]['rect']
    scales = []
    for phase, at in [('press', .517), ('held', .6), ('release', .75), ('rest', .95)]:
        screen = render('icon-' + phase, events=[e for e in events if e['t'] <= at],
                        capture_at=at, scale=2)
        check_same_rects(before, screen, phase, ('play', 'last-epoch', 'timeline-controls'))
        button = screen[key]
        left, top, width, height = button['rect']
        assert abs(left + width / 2 - x - w / 2) < .1, phase
        assert abs(top + height / 2 - y - h / 2) < .1, phase
        assert button['help'] == before[key]['help'] and button['focusable'], phase
        assert screen['cursor-time']['text'] == ('T + 4.000 s' if at < .7 else 'T + 4.100 s'), phase
        scales.append(button['scale'])
    pressing, held, releasing, rest = scales
    assert .89 < held < pressing < 1 and held < releasing < rest == 1, scales
    check_same_rects(before, screen, 'rest', (key,))


def check_sidebar_drags(render, before):
    for dock, grip, dx, stationary in (
            ('runs-dock', 'resize-runs', 24, ('configuration-dock',)),
            ('configuration-dock', 'resize-configuration', -24, ('runs-dock', 'timeline-panel'))):
        x, y, w, h = before[grip]['rect']
        x, y = x + w / 2, y + h / 2
        hover = dict(t=0.25, type='move', x=x, y=y)
        poised = render(grip + '-cursor', events=[hover])
        assert poised[grip].get('cursor') == 'col-resize', (grip, poised[grip])
        moved = render(grip + '-drag', events=[hover, dict(t=0.4, type='down', x=x, y=y),
                       dict(t=0.55, type='move', x=x + dx, y=y), dict(t=0.65, type='up', x=x + dx, y=y),
                       dict(t=0.75, type='move', key='workbench-logo')])
        check_partitions(moved, grip + '-drag')
        growth = moved[dock]['rect'][2] - before[dock]['rect'][2]
        assert abs(growth - abs(dx)) <= SEAM_TOLERANCE, (grip, growth)
        check_same_rects(before, moved, grip + '-drag', stationary)


def check_acquisition(render, path):
    """Read the exported cells independently of the plot and compare interactive slices."""
    page = 'view-acquisition'
    base = (page, 'acquisition-prn', 'acquisition-prn-g16', 'acquisition-reset', 'acquisition-scale-db')
    heat, surface = 'acquisition-heatmap', 'acquisition-surface'
    code, doppler = 'acquisition-code-slice', 'acquisition-doppler-slice'
    readout = 'acquisition-cursor-readout'
    original = render('matrix-origin', *base)
    assert original['acquisition-scan-prn']['text'] == 'G16'
    assert original['acquisition-scan-source']['text'] == 'Simulated scan'
    assert original['acquisition-scan-time']['text'] == 'T + 1.000 s'
    assert original['cursor-time']['text'] == 'T + 4.000 s'
    assert 'acquisition-scan-selector' not in original
    repeated = render('matrix-reacquired', 'jump-REACQ', page)
    assert repeated['acquisition-scan-prn']['text'] == 'G16'
    assert repeated['acquisition-scan-index']['text'] == '2 / 2'
    assert repeated['acquisition-scan-previous']['focusable'] and not repeated['acquisition-scan-next']['focusable']
    first = render('matrix-earlier', 'jump-REACQ', page, 'acquisition-scan-previous')
    assert first['acquisition-scan-index']['text'] == '1 / 2'
    assert first['acquisition-scan-time']['text'] == 'T + 1.000 s'
    assert first['cursor-time']['text'] == 'T + 6.400 s'
    for k in (heat, code, doppler):
        x, y, w, h = original[k]['rect']
        left, top, width, height = original['Acquisition']['rect']
        assert w > 135 and h > 30 and x >= left and y >= top
        assert x + w <= left + width + TOLERANCE and y + h <= top + height + TOLERANCE

    dest = path / 'G16.csv'
    render('matrix-save', *base, 'acquisition-zoom-peak', 'acquisition-export-grid',
           events=[dict(t=3.95, type='file-dialog', path=str(dest))])
    with dest.open(encoding='utf-8', newline='') as file:
        rows = list(csv.DictReader(file))
    assert {(r['source'], r['prn'], r['window_start_ms']) for r in rows} == {('simulated', '16', '1000')}
    cells = {(float(r['doppler_hz']), float(r['code_phase_chips'])): float(r['power']) for r in rows}
    hz = sorted({f for f, _ in cells})
    chips = sorted({c for _, c in cells})
    assert len(hz) * len(chips) == len(rows) == len(cells)
    assert list(cells) == [(f, c) for f in hz for c in chips]
    peak = max(cells, key=cells.get)
    for r, power in zip(rows, cells.values()):
        assert abs(10 * math.log10(power / cells[peak]) - float(r['relative_db'])) < 1e-9

    def expect(frame, point, linear=False):
        f, c = point
        ratio = cells[point] / cells[peak]
        power = f'{ratio:.4f}' if linear else f'{10 * math.log10(ratio):.2f} dB'
        assert f'{f:+.3f} Hz · {c:.4f} chip · {power}' in frame[readout]['text'], frame[readout]
        assert frame['cursor-time']['text'] == original['cursor-time']['text']

    expect(original, peak)
    middle = (min(hz, key=abs), min(chips, key=lambda x: abs(x - 511.0)))
    for name, key, expected in [('heat', heat, middle), ('code', code, (peak[0], middle[1])),
                                ('doppler', doppler, (middle[0], peak[1]))]:
        over = dict(t=2.85, type='move', key=key)
        expect(render('matrix-hover-' + name, *base, events=[over]), expected)
        expect(render('matrix-pin-' + name, *base, events=[dict(over, type='tap'),
               dict(t=3.12, type='move', key='workbench-logo')]), expected)
    expect(render('matrix-linear', *base, 'acquisition-scale-linear'), peak, linear=True)
    rotated = render('matrix-3d', *base, 'acquisition-zoom-peak', 'acquisition-view-3d')
    assert surface in rotated and heat not in rotated and code in rotated and doppler in rotated
    sx, sy, sw, sh = rotated[surface]['rect']
    left, top, width, height = rotated['Acquisition']['rect']
    assert sw > 350 and sh > 300 and sx >= left and sy >= top, rotated[surface]['rect']
    assert sx + sw <= left + width + TOLERANCE and sy + sh <= top + height + TOLERANCE
    for key in (code, doppler):
        x, y, w, h = rotated[key]['rect']
        assert x >= sx + sw and h > 100 and w > 150 and y + h <= top + height + TOLERANCE
    expect(rotated, peak)
    summary = render('matrix-summary', page, 'acquisition-view-overview')
    assert 'acquisition-table' in summary and 'acquisition-log' in summary and heat not in summary
    visible_in(summary, 'acquisition-table', 'acquisition-table-scroll')
    sorted_log = render('matrix-sort', page, 'acquisition-view-overview', 'acquisition-table-sort-1')
    assert sorted_log['acquisition-table-sort-1']['help'].endswith('Descending')
    assert sorted_log['acq-g11']['rect'][1] < sorted_log['acq-g01']['rect'][1]
    check_same_rects(summary, sorted_log, 'matrix-sort', ['acquisition-table', 'acquisition-table-sort-1'])
    for size in ('540x520', '1080x760'):
        log = render('matrix-log-' + size, page, 'acquisition-view-overview', 'acquisition-table-sort-4', size=size)
        visible_in(log, 'acquisition-table', 'acquisition-table-scroll')
        assert log['acquisition-table-sort-4']['help'] == 'Sort by LATEST s · Descending'
        tree = json.loads((path / ('matrix-log-' + size + '.tree.json')).read_bytes())
        row_cells = [e for e in tree['elements'] if '/acq-g03/' in e['path'] and e.get('text')]
        assert [e['text'] for e in row_cells] == ['G03', '3.20×', '-3111', '25.0', '0.500', '1', 'Detected', 'Locked']
        assert not any(e.get('textCut') for e in row_cells)
        left, _, width, _ = log['acquisition-table-scroll']['rect']
        for item in row_cells:
            x, _, w, _ = item['rect']
            assert left - TOLERANCE <= x and x + w <= left + width + TOLERANCE, (size, item)
        compact = render('matrix-compact-' + size, *base, size=size)
        expect(compact, peak)
        for key in (heat, code, doppler, 'acquisition-export-grid'):
            x, _, w, _ = compact[key]['rect']
            assert x >= 0 and w > 0 and x + w <= int(size.split('x')[0]) + TOLERANCE, (size, key)


def check_single_satellite(render):
    """The same instant must drive all four lanes, navigation and the shared cursor."""
    toggle = 'tracking-single-toggle'
    canvas = 'tracking-single-canvas'
    taps = ('view-tracking', 'tracking-prn-g16', toggle)
    keys = ['tracking-single-' + metric + '-value' for metric in ('cn0', 'doppler', 'pll-lock', 'dll-error')]

    def readings(frame):
        return [frame[k]['text'] for k in keys]

    unselected = render('single-unselected', 'view-tracking')
    assert canvas not in unselected and 'tracking-selected-value' not in unselected
    assert 'select a satellite' in unselected[toggle]['help'].lower()
    frame = render('single-g16', *taps)
    assert frame['tracking-single-prn-value']['text'] == 'G16'
    for key in ('correlator-plot', 'profile-delta-ratio'):
        visible_in(frame, key, 'Tracking')
    assert 'Simulation' in frame['profile-legend']['text']
    assert 'tracking-single-restored' in frame
    assert readings(frame) == ['36.2', '-380', '0.948', '0.030']
    assert 'SF5' in frame['tracking-single-nav-detail']['text']
    x, y, w, h = frame[canvas]['rect']
    _, top, _, height = frame['Tracking']['rect']
    assert top <= y and y + h <= top + height + TOLERANCE
    # The center of the chart lies inside the simulated G16 outage. The stored
    # telemetry still has earlier subframes, which must not leak into the gap.
    over = dict(t=1.75, type='move', key=canvas)
    gap = render('single-hover', *taps, events=[over])
    assert gap['cursor-time']['text'] == 'T + 4.000 s'
    assert gap['tracking-single-time-value']['text'] == '6 s'
    assert readings(gap) == ['—'] * 4 and not gap['tracking-single-nav-detail'].get('text')
    restored = render('single-leave', *taps, events=[over, dict(t=2.05, type='move', key='workbench-logo')])
    assert readings(restored) == readings(frame)
    assert restored['tracking-single-nav-detail']['text'] == frame['tracking-single-nav-detail']['text']
    drag = [dict(t=t, type=kind, x=x + 7 + (w - 14) * fraction, y=y + h * 0.9)
            for t, kind, fraction in [(1.65, 'down', 0.5), (1.86, 'move', 0.75), (2.0, 'up', 0.75)]]
    moved = render('single-drag', *taps, events=drag)
    assert moved['cursor-time']['text'] == 'T + 9.000 s'
    assert readings(moved) == ['41.4', '-334', '0.950', '0.033']
    lost = render('single-loss', 'jump-LOSS', 'view-tracking', toggle)
    assert lost['cursor-time']['text'] == 'T + 5.200 s' and readings(lost) == ['—'] * 4
    assert lost['tracking-single-nav-value']['text'] == 'Loss of lock'
    assert 'profile-gap' in lost and 'correlator-plot' not in lost
    relocked = render('single-reacquired', 'jump-REACQ', 'view-tracking', toggle)
    assert relocked['cursor-time']['text'] == 'T + 6.400 s'
    assert 'correlator-plot' in relocked and 'profile-gap' not in relocked
    assert readings(relocked) == ['39.9', '-371', '0.967', '-0.030']
    other = render('single-switch', *taps, 'tracking-single-prn-g31')
    assert other['tracking-single-prn-value']['text'] == 'G31'
    assert 'tracking-single-restored' not in other
    assert other['cursor-time']['text'] == 'T + 4.000 s' and readings(other)[0] == '39.9'
    cleared = render('single-clear', *taps, 'tracking-single-prn-g16')
    assert canvas not in cleared and 'tracking-selected-status' not in cleared
    closed = render('single-close', *taps, toggle)
    assert 'tracking-history' in closed and closed['tracking-selected-value']['text'] == '36.2'
    ticks = ['tracking-single-tick-' + str(i) for i in range(3)]
    shell = ('workbench-header', 'status-strip', 'analysis-dock', 'analysis-views', 'Tracking',
             'timeline-panel', 'timeline-controls', 'timeline', 'time-ruler', 'cursor-time')
    history = ('tracking-history-panel', 'tracking-history-heading', 'tracking-history')
    single = ('tracking-single-panel', 'tracking-single-prn', canvas,
              'tracking-single-zoom-in', toggle, *keys, *ticks)
    wide_shell = (*shell, 'runs-dock', 'configuration-dock', 'resize-runs', 'resize-configuration')
    for name, state in [('select', frame), ('switch', other), ('clear', cleared), ('close', closed)]:
        check_same_rects(unselected, state, 'single-' + name, wide_shell)
    check_same_rects(unselected, cleared, 'single-clear history', history)
    check_same_rects(unselected, closed, 'single-close history', history)
    check_same_rects(frame, other, 'single-switch chart', single)

    # Tick density depends on canvas width. Check the complete scale and its
    # placement against an untouched chart at the same size after each reset.
    def tick_labels(screen):
        return {k: v['text'] for k, v in screen.items() if k.startswith('tracking-single-tick-')}

    for size in ('540x520', '1080x760', '1568x900'):
        original = render('single-original-' + size, *taps, size=size)
        zoomed = render('single-zoom-' + size, *taps, 'tracking-single-zoom-in', size=size)
        reset = render('single-reset-' + size, *taps, 'tracking-single-zoom-in', 'tracking-single-reset', size=size)
        extra = {'tracking-single-zoom-out', 'tracking-single-reset'}
        assert not extra & original.keys() and not extra & reset.keys() and extra <= zoomed.keys(), size
        check_same_rects(original, zoomed, 'single-zoom-' + size, (canvas, 'tracking-single-zoom-in', toggle))
        initial = tick_labels(original)
        assert original['tracking-single-nav-legend']['rect'][3] <= 17, size
        assert len(initial) >= 3 and tick_labels(reset) == initial, (size, initial, tick_labels(reset))
        assert len(tick_labels(zoomed)) >= 3 and tick_labels(zoomed) != initial
        check_same_rects(original, reset, 'single-reset-' + size, (canvas, *initial))
        assert readings(zoomed) == readings(reset) == readings(frame)
        assert zoomed['cursor-time']['text'] == reset['cursor-time']['text'] == 'T + 4.000 s'
        left, _, width, _ = reset['Tracking']['rect']
        for key in [toggle, canvas, *keys, *ticks]:
            x, _, w, _ = reset[key]['rect']
            assert left <= x and w > 0 and x + w <= left + width + TOLERANCE, (size, key)
        if size == '540x520':
            plain = render('single-unselected-min', 'view-tracking', size=size)
            switched = render('single-switch-min', *taps, 'tracking-single-prn-g31', size=size)
            deselected = render('single-clear-min', *taps, 'tracking-single-prn-g16', size=size)
            assert switched['tracking-single-prn-value']['text'] == 'G31'
            assert canvas not in deselected and 'tracking-selected-status' not in deselected
            for name, state in [('select', reset), ('switch', switched), ('clear', deselected)]:
                check_same_rects(plain, state, 'single-' + name + '-min', shell)
            check_same_rects(reset, switched, 'single-switch-min chart', single)
            check_same_rects(plain, deselected, 'single-clear-min history', history)


def check_real_if(render, language, **options):
    def edit(t, key, value):
        return [dict(t=t, type='tap', key=key), dict(t=t+.15, type='key', name='a', cmd=True),
                dict(t=t+.25, type='type', text=value)]

    zh = language == 'zh'
    prefix = f'{language}-real-if-'
    rate = edit(1.4, 'config-sample-rate', '10230')
    offset = edit(2.1, 'config-intermediate-frequency', '2557500')
    real = render(prefix + 'separate', 'new-analysis', 'layout-real', events=rate + offset,
                  capture_at=3.0, **options)
    assert real['real-input-if']['text'] == '2557500 Hz'
    assert ('非零中频' if zh else 'nonzero IF') in real['real-if-hint']['text']
    assert ('镜像峰' if zh else 'Symmetric peaks') in real['real-input-note']['text']
    assert real['real-if-hint']['color'] == real['real-input-note']['color']
    for key in ('real-input-if', 'real-input-note'):
        visible_in(real, key, 'draft-check')
    x, y, width, _ = real['real-input-if']['rect']
    note_x, note_y, _, _ = real['real-input-note']['rect']
    assert x + width < note_x and abs(note_y - y) <= TOLERANCE
    compact = render(prefix + 'compact', 'nav-runs', 'new-analysis', 'layout-real', size='540x520',
                     events=edit(2.1, 'config-intermediate-frequency', '-1995000'), capture_at=3.0, **options)
    assert ('采样率的一半' if zh else 'half the sample rate') in compact['real-if-hint']['text']
    assert compact['real-if-hint']['color'] == compact['config-mode']['color']
    check = render(prefix + 'check', 'nav-runs', 'new-analysis', 'layout-real', 'nav-analysis',
                   size='540x520', **options)
    visible_in(check, 'real-input-note', 'empty-analysis')
    _, y, _, height = check['real-input-if']['rect']
    assert check['real-input-note']['rect'][1] >= y + height
    for screen in (real, compact):
        edge = 0
        for key in ('config-intermediate-frequency', 'real-if-hint', 'config-duration'):
            visible_in(screen, key, 'configuration-dock')
            _, y, _, height = screen[key]['rect']
            assert y >= edge, (key, y, edge)
            edge = y + height


def check_real_input(render, path, release):
    # Odd byte counts are valid for signed 8-bit real recordings only.
    raw = path / 'real.i8'
    raw.write_bytes(bytes((1, 2, 3, 255)) * 4100 + bytes((127,)))
    drop = dict(t=.25, drop_files={'paths': [str(raw)], 'at': [780, 360]})
    layout = dict(t=.80, type='tap', key='layout-real')
    odd = render('real-odd', events=[drop, layout], capture_at=1.5)
    if release >= (0, 8, 9):
        assert 'recording-check-error' not in odd and 'complete real samples' in odd['draft-error']['text']
    else:
        assert 'complete real samples' in odd['recording-check-error']['text']
    assert 'real-if-hint' not in odd and 'real-input-note' not in odd
    render('real-file', events=[drop, layout, dict(t=1.35, type='tap', key='format-int8'),
                                dict(t=1.90, type='tap', key='start-analysis'),
                                dict(t=2.45, type='mark', name='saved', key='record-1', wait_s=25)],
           capture_at=3.0)
    with closing(sqlite3.connect(path / 'real-file.sqlite3')) as db:
        source, samples, outcome = db.execute('SELECT source, samples, outcome FROM analysis_runs').fetchone()
    assert outcome == 'Complete' and samples == raw.stat().st_size
    assert json.loads(source)['File']['format'] == 'RealInt8'
    raw.unlink()
    replay = render('real-signal', 'view-iq', library='real-file')
    assert {'iq-level-legend-0', 'iq-dc-legend-0'} <= replay.keys()
    assert not {'iq-level-legend-1', 'iq-dc-legend-1'} & replay.keys()
    texts = {e.get('text') for e in json.loads((path / 'real-signal.tree.json').read_bytes())['elements']}
    assert {'RMS I', 'Real input'} <= texts and not {'I/Q gain', 'Quadrature', 'RMS I / Q'} & texts


def check_sparse_replay(render, path):
    # A capture can keep a 1 ms epoch every ~150 ms plus irregular event epochs.
    # Build an isolated fixture from the saved example. Never edit a completed run.
    with sqlite3.connect(path / 'demo.sqlite3') as db:
        source, settings, snapshot = db.execute('SELECT source, settings, snapshot FROM analysis_runs').fetchone()
        schema, = db.execute("SELECT sql FROM sqlite_master WHERE type='table' AND name='analysis_runs'").fetchone()
    run = json.loads(snapshot)
    rate = json.loads(settings)['sample_rate_hz']
    indices = [0, 10, 20, 39, 40, 43, 48, 51, 52, 55, 60, 63, 64, 72, 100, 119]
    run['epochs'] = [run['epochs'][i] for i in indices]
    for epoch in run['epochs']:
        epoch['samples'] = rate // 1000
    last = run['epochs'][-1]
    run['samples'] = last['start_sample'] + last['samples']
    value = next(s['cn0'] for s in run['epochs'][indices.index(43)]['telemetry']['satellites'] if s['prn'] == 16)
    saved = json.dumps(run)
    library = path / 'sparse.sqlite3'
    with sqlite3.connect(library) as db:
        db.execute(schema)
        db.execute("""INSERT INTO analysis_runs (source, settings, outcome, started_at, samples, scans, detected, snapshot)
                      VALUES (?, ?, 'Complete', 0, ?, 0, 0, ?)""", (source, settings, run['samples'], saved))
    taps = ('view-tracking', 'tracking-prn-g16', 'tracking-single-toggle')
    base = render('sparse-base', *taps, library='sparse')
    x, y, width, height = base['tracking-single-canvas']['rect']
    # The pointer lies far outside the saved 1 ms blocks. The nearest saved
    # snapshot is at 4.3 s, regardless of the number of events before it.
    over = dict(t=1.8, type='move', x=x + 7 + (width - 14) * 4.21 * rate / run['samples'], y=y + height / 3)
    preview = render('sparse-hover', *taps, library='sparse', events=[over])
    assert preview['cursor-time']['text'] == base['cursor-time']['text']
    assert preview['tracking-single-time-value']['text'] == '4.3 s'
    assert preview['tracking-single-cn0-value']['text'] == f'{value:.1f}'
    seek = render('sparse-seek', *taps, library='sparse', events=[
        dict(over, type='tap'), dict(t=2.15, type='move', key='workbench-logo')])
    assert seek['cursor-time']['text'] == 'T + 4.300 s'
    assert seek['tracking-single-cn0-value']['text'] == f'{value:.1f}'
    for name in ('sparse', 'sparse-base', 'sparse-hover', 'sparse-seek'):
        with sqlite3.connect(path / (name + '.sqlite3')) as db:
            assert db.execute('SELECT settings, snapshot FROM analysis_runs').fetchall() == [(settings, saved)], name


def write_event_replay(path, library, row):
    with sqlite3.connect(path / 'demo.sqlite3') as db:
        schema, = db.execute("SELECT sql FROM sqlite_master WHERE type='table' AND name='analysis_runs'").fetchone()
    with sqlite3.connect(path / (library + '.sqlite3')) as db:
        db.execute(schema)
        db.execute("""INSERT INTO analysis_runs (source, settings, outcome, started_at, samples, scans, detected, snapshot)
                      VALUES (?, ?, 'Complete', 0, ?, ?, ?, ?)""", row)


def check_end_events(render, library, epoch, offset, endpoint='109.662 s'):
    messages = epoch['telemetry']['events']
    base = ('last-epoch', 'events')
    ids = {prn: [offset + i for i, text in enumerate(messages) if text.split()[:2] == ['TRK', prn]]
           for prn in ('G10', 'G16')}
    assert {prn: len(group) for prn, group in ids.items()} == {'G10': 10, 'G16': 6}
    grouped = render(library + '-grouped', *base, library=library)
    assert grouped['cursor-time']['text'] == f'T + {endpoint}'
    assert len(messages) == 16
    active = []
    for prn, group in ids.items():
        first = group[0]
        visible_in(grouped, f'event-{first}', 'event-rows')
        assert grouped[f'event-time-{first}']['text'] == endpoint
        assert grouped[f'event-satellite-{first}']['text'] == prn
        # Only the final recovery can be confirmed by this saved channel state.
        transitions = [messages[i - offset].split()[2] for i in group]
        assert set(transitions) == {'weak', 'recovered'}, transitions
        confirmed = transitions[-1] == 'recovered' and channel_at(epoch, int(prn[1:])) == 'Healthy'
        counts = {}
        for i, transition in enumerate(transitions):
            category = 'TRK' if transition == 'weak' else 'Lock unconfirmed'
            if confirmed and i == len(group) - 1:
                category = 'Lock confirmed'
            counts[category] = counts.get(category, 0) + 1
        expected = ' · '.join(f'{kind} ×{n}' for kind, n in counts.items())
        assert grouped[f'event-types-{first}']['text'] == expected, (prn, expected)
        assert grouped[f'event-count-{first}']['text'] == f'{len(group)} events'
        active.append(grouped[f'event-group-{first}']['fill'])
        assert all(f'event-{i}' not in grouped for i in group[1:])
        opened = render(library + '-expand-' + prn, *base, f'event-expand-{first}', library=library)
        details = [opened[f'event-detail-{i}'] for i in group]
        assert [item['text'] for item in details] == [messages[i - offset] for i in group]
        assert [opened[f'event-ordinal-{i}']['text'] for i in group] == [str(i - offset + 1) for i in group]
        assert all(a['rect'][1] < b['rect'][1] for a, b in zip(details, details[1:])), prn
        visible_in(opened, f'event-detail-{first}', 'event-rows')
    inactive = {event['fill'] for key, event in grouped.items()
                if key.startswith('event-group-') and int(key.rsplit('-', 1)[1]) < offset}
    assert len(set(active)) == 1 and inactive and active[0] not in inactive

    raw = render(library + '-original-order', *base, 'event-raw-order', library=library)
    originals = [raw[f'event-original-{offset + i}'] for i in range(len(messages))]
    assert [item['text'] for item in originals] == [f'{i}  {text}' for i, text in enumerate(messages, 1)]
    assert all(a['rect'][1] < b['rect'][1] for a, b in zip(originals, originals[1:]))
    return {prn: group[0] for prn, group in ids.items()}


def visible_in(screen, key, viewport):
    x, y, w, h = screen[key]['rect']
    left, top, width, height = screen[viewport]['rect']
    assert w > 0 and h > 0 and screen[key]['opacity'] > 0.99, (key, screen[key])
    assert left <= x + TOLERANCE and x + w <= left + width + TOLERANCE, (key, x, w, left, width)
    assert top <= y + TOLERANCE and y + h <= top + height + TOLERANCE, (key, y, h, top, height)


def snapshot_times(run, settings):
    samples_per_ms = max(1, json.loads(settings)['sample_rate_hz'] // 1000)
    return [epoch['start_sample'] // samples_per_ms for epoch in run['epochs']]


def channel_at(epoch, prn):
    return next((sat['channel'] for sat in epoch['telemetry']['satellites'] if sat['prn'] == prn), None)


def check_recorded_loss(run, times):
    epochs = run['epochs']
    assert 46_999 in times
    for index, (ms, epoch) in enumerate(zip(times, epochs)):
        if ms <= 46_999:
            continue
        losses = [event for event in epoch['telemetry']['events'] if event.split()[:1] == ['LOSS']]
        if losses:
            break
    else:
        raise AssertionError('Recording has no saved LOSS after 46.999 s')

    assert (times[index - 1], times[index]) == (47_040, 47_187), times[index - 1:index + 1]
    assert 0 < epochs[index - 1]['start_sample'] - epochs[index - 2]['start_sample'] < (
        epoch['start_sample'] - epochs[index - 1]['start_sample'])
    assert losses == ['LOSS G13', 'LOSS G14', 'LOSS G15', 'LOSS G17'], losses
    assert channel_at(epochs[index - 1], 13) == 'Tracking'
    assert channel_at(epoch, 13) == 'Lost'
    for prn in (3, 16):
        assert channel_at(epochs[index - 1], prn) == channel_at(epoch, prn) == 'Healthy', prn
    later = epochs[index + 1:]
    assert next(ms for ms, e in zip(times[index + 1:], later) if 'LOSS G13' in e['telemetry']['events']) == 52_185
    assert any(event.split()[:2] == ['REACQ', 'G13'] for e in later for event in e['telemetry']['events'])
    assert all(channel_at(e, 13) != 'Healthy' for e in later), 'G13 regained confirmed lock after 47.187 s'


def check_simulated_loss(run, settings):
    epochs = run['epochs']
    times = snapshot_times(run, settings)
    loss = times.index(5_200)
    assert 'LOSS G16' in epochs[loss]['telemetry']['events']
    assert channel_at(epochs[loss - 1], 16) == 'Healthy'
    recovery = next((i for i in range(loss, len(epochs)) if channel_at(epochs[i], 16) == 'Healthy'), None)
    assert recovery is not None and times[recovery] == 6_400, recovery
    assert all(channel_at(e, 16) == 'Lost' for e in epochs[loss:recovery])
    assert any(event.split()[:2] == ['REACQ', 'G16'] for event in epochs[recovery]['telemetry']['events'])
    assert 'TRK G16 locked' in epochs[recovery]['telemetry']['events']


def load_event_recording(library):
    with closing(sqlite3.connect(library.resolve().as_uri() + '?mode=ro&immutable=1', uri=True)) as db:
        records = db.execute("""SELECT source, settings, samples, scans, detected, snapshot FROM analysis_runs
                               WHERE outcome='Complete' AND snapshot IS NOT NULL ORDER BY id DESC""")
        for record in records:
            run = json.loads(record[-1])
            times = snapshot_times(run, record[1])
            if times and times[-1] in (109_661, 109_662):
                assert 'File' in json.loads(record[0]), record[0]
                check_recorded_loss(run, times)
                return record, run
    raise AssertionError(f'No complete LabSat L1 recording ending at 109.661 or 109.662 s in {library}')


def loss_review_key(run, index, prn):
    epochs = run['epochs']
    offset = sum(len(epoch['telemetry']['events']) for epoch in epochs[:index])
    tag = f'G{prn:02}'
    for ordinal, event in enumerate(epochs[index]['telemetry']['events']):
        if tag in event.split():
            return f'diagnose-loss-{offset + ordinal}'
    raise AssertionError(f'No saved event for {tag} at snapshot {index}')


def check_loss_review(render, path, recording):
    record, run = recording
    index = snapshot_times(run, record[1]).index(47_187)
    diagnose = loss_review_key(run, index, 13)
    setup = [dict(t=0.25, type='tap', key='events'), dict(t=0.80, type='tap', key='jump-seconds'),
             dict(t=1.03, type='type', text='47.187', every=0.035), dict(t=1.30, type='key', name='Enter')]
    open_review = [*setup, dict(t=1.90, type='tap', key=diagnose)]
    check_recorded_filters(render, run, index, setup)
    for size in ('1568x900', '540x520'):
        name = 'recorded-loss-' + size
        located = render(name + '-event', library='event-recording', size=size, events=setup, capture_at=1.85)
        assert located['cursor-time']['text'] == 'T + 47.187 s'
        visible_in(located, 'jump-seconds', 'event-list')
        visible_in(located, diagnose, 'event-rows')
        visible_in(located, 'event-' + diagnose.removeprefix('diagnose-loss-'), 'event-rows')
        screen = render(name, library='event-recording', size=size, events=open_review, capture_at=2.55)
        assert screen['cursor-time']['text'] == 'T + 47.187 s'
        assert screen['tracking-single-prn-value']['text'] == 'G13'
        assert screen['loss-review-message']['text'] == 'LOSS G13'
        assert screen['loss-review-classification']['text'] == 'Trial tracking failed'
        assert not {'loss-review-before', 'loss-review-recovery', 'loss-review-duration',
                    'loss-review-unrecovered', 'loss-review-prior-missing'} & screen.keys()
        assert screen['tracking-single-no-locked-data']['text'] == 'No confirmed lock for this satellite in this run'
        assert screen['tracking-single-nav-value']['text'] == 'Unconfirmed lock'
        for suffix, expected in (('time', '47.040 s'), ('gap', '147 ms'), ('state', 'Trial tracking'),
                                 ('cn0', '15.6 dB-Hz'), ('doppler', '+425 Hz'),
                                 ('pll', '0.071'), ('dll', '+0.216 chip')):
            key = 'loss-review-prior-' + suffix
            assert screen[key]['text'] == expected, (key, screen[key])
            visible_in(screen, key, 'Tracking')
        for control in ('loss-review-event', 'loss-review-compare'):
            visible_in(screen, control, 'Tracking')
        check_partitions(screen, name)

        comparison = [*open_review, dict(t=2.55, type='tap', key='loss-review-compare'),
                      dict(t=3.20, type='tap', key='loss-compare-g16')]
        if size == '540x520':
            comparison.append(dict(t=3.85, type='tap', key='analysis-pane-switcher/activate-right-pane'))
        compared_name = name + '-comparison'
        compared = render(compared_name, library='event-recording', size=size, events=comparison, capture_at=4.50)
        assert compared['cursor-time']['text'] == 'T + 47.187 s'
        elements = json.loads((path / (compared_name + '.tree.json')).read_bytes())['elements']
        for control in ('timeline', 'cursor-time'):
            assert sum(e.get('key') == control for e in elements) == 1, control
        sides = [('right', 'G16')]
        if size != '540x520':
            sides.append(('left', 'G13'))
            assert compared['inspector-prn']['text'] == 'G13'
        else:
            assert 'analysis-left' not in compared
            visible_in(compared, 'analysis-pane-switcher', 'analysis-dock')
        for side, prn in sides:
            pane = 'analysis-' + side
            prn_keys = [e for e in elements if e.get('key') == 'tracking-single-prn-value'
                        and pane in e['path'].split('/')[:-1]]
            assert len(prn_keys) == 1 and prn_keys[0]['text'] == prn, (pane, prn_keys)
            visible_in({pane: compared[pane], 'prn': prn_keys[0]}, 'prn', pane)

    for control, time in [('previous-snapshot', '47.040'), ('next', '52.185')]:
        steps = [*open_review, dict(t=2.55, type='tap', key='loss-review-' + control)]
        moved = render('recorded-loss-' + control, library='event-recording', events=steps, capture_at=3.20)
        assert moved['cursor-time']['text'] == f'T + {time} s'
        assert moved['tracking-single-prn-value']['text'] == 'G13'
        assert moved['loss-review-classification']['text'] == 'Trial tracking failed'
        assert moved['loss-review-message']['text'] == 'LOSS G13'
        for metric in ('cn0', 'doppler', 'pll-lock', 'dll-error'):
            assert moved[f'tracking-single-{metric}-value']['text'] == '—'


def incident_filters(render, library, setup, counts):
    # The semantic choices follow the raw event types in a scrollable menu.
    steps = [*setup, dict(t=1.90, type='tap', key='event-type-filter')]
    menu = render(library + '-incident-menu', library=library, events=steps, capture_at=2.50)
    x, y, w, h = menu['event-filter-scroll']['rect']
    for kind, (label, count) in counts.items():
        item = menu['event-type-filter-' + kind]
        assert item['label'] == f'{label} · {count}', (kind, item)

    def select(kind):
        key = 'event-type-filter-' + kind
        _, top, _, height = menu[key]['rect']
        actions = steps.copy()
        if top + height > y + h:
            actions.append(dict(t=2.55, type='scroll', x=x + w / 2, y=y + h / 2, dy=y - top))
        actions.append(dict(t=3.20, type='tap', key=key))
        screen = render(library + '-filter-' + kind, library=library, events=actions, capture_at=3.85)
        assert 'event-filter-options' not in screen
        if kind in counts and counts[kind][1] == 0:
            assert screen['event-no-matches']['text'] == 'No matching events' and 'event-rows' not in screen
        return screen

    return select


def check_recorded_filters(render, run, index, setup):
    select = incident_filters(render, 'event-recording', setup, {
        'trial-failed': ('Trial tracking failed', 414), 'confirmed-loss': ('Confirmed loss of lock', 0),
        'unconfirmed-loss': ('Loss unconfirmed', 0), 'lock-restored': ('Lock restored', 0),
    })
    epochs = run['epochs']
    assert sum(event.split()[:1] == ['LOSS'] for e in epochs for event in e['telemetry']['events']) == 414
    offset = sum(len(e['telemetry']['events']) for e in epochs[:index])
    first = offset + epochs[index]['telemetry']['events'].index('LOSS G13')
    for kind in ('loss', 'trial-failed'):
        screen = select(kind)
        assert ('event-loss-stats' in screen) == (kind == 'loss')
        assert screen['event-range']['text'].endswith(' · 414 events')
        assert screen[f'event-types-{first}']['text'] == 'Trial failed ×1'
        assert screen[f'event-time-{first}']['text'] == '47.187 s'
        assert screen[f'event-satellite-{first}']['text'] == 'G13'
        visible_in(screen, f'diagnose-loss-{first}', 'event-rows')
    for kind in ('confirmed-loss', 'lock-restored'):
        assert select(kind)['cursor-time']['text'] == 'T + 47.187 s'


def check_simulated_review(render, demo, demo_settings):
    times = snapshot_times(demo, demo_settings)
    setup = [dict(t=0.25, type='tap', key='jump-LOSS'), dict(t=0.80, type='tap', key='events'),
             dict(t=1.35, type='tap', key='event-raw-order')]
    select = incident_filters(render, 'demo', setup, {
        'trial-failed': ('Trial tracking failed', 0), 'confirmed-loss': ('Confirmed loss of lock', 1),
        'unconfirmed-loss': ('Loss unconfirmed', 0), 'reacquiring': ('Reacquisition search', 0),
        'reacq-detected': ('Reacquisition detection', 1), 'reacq-unconfirmed': ('Reacquisition unconfirmed', 0),
        'lock-restored': ('Lock restored', 1),
    })
    assert select('trial-failed')['cursor-time']['text'] == 'T + 5.200 s'
    detection = demo['epochs'][times.index(6_400)]['telemetry']['events'][0]
    assert detection.startswith('REACQ G16 ')
    for kind, time, original in [('confirmed-loss', '5.200 s', '1  LOSS G16'),
                                 ('reacq-detected', '6.400 s', '1  ' + detection)]:
        screen = select(kind)
        assert screen['event-range']['text'] == '1–1 of 1 events'
        row, = [key.removeprefix('event-original-') for key in screen if key.startswith('event-original-')]
        assert screen[f'event-original-{row}']['text'] == original
        assert screen[f'event-time-{row}']['text'] == time and screen[f'event-satellite-{row}']['text'] == 'G16'
    restored = select('lock-restored')
    assert restored['event-range']['text'] == '1–1 of 1 groups · 1 event'
    row, = [key.removeprefix('event-types-') for key in restored if key.startswith('event-types-')]
    assert restored[f'event-types-{row}']['text'] == 'Lock restored ×1'
    assert restored[f'event-time-{row}']['text'] == '6.400 s' and restored[f'event-satellite-{row}']['text'] == 'G16'
    assert f'diagnose-loss-{row}' not in restored
    simulated = loss_review_key(demo, times.index(5_200), 16)
    before = render('simulated-loss-before', 'jump-LOSS', 'events', simulated, 'loss-review-before', library='demo')
    assert before['cursor-time']['text'] == 'T + 5.100 s' and before['tracking-single-prn-value']['text'] == 'G16'
    assert before['tracking-single-cn0-value']['text'] != '—'
    recovered = render('simulated-loss-review', 'jump-LOSS', 'events', simulated, 'loss-review-recovery', library='demo')
    assert recovered['cursor-time']['text'] == 'T + 6.400 s'
    assert recovered['tracking-single-prn-value']['text'] == 'G16'
    assert recovered['tracking-single-cn0-value']['text'] == '39.9'
    assert recovered['loss-review-message']['text'] == 'LOSS G16'
    assert recovered['loss-review-classification']['text'] == 'Confirmed loss of lock'
    assert recovered['loss-review-prior-time']['text'] == '5.100 s'
    assert recovered['loss-review-prior-gap']['text'] == '100 ms'
    assert recovered['loss-review-prior-state']['text'] == 'Locked'
    assert 'loss-review-before' in recovered and 'loss-review-previous-snapshot' not in recovered
    assert recovered['loss-review-duration']['text'] == 'Observed loss interval · 1.200 s'
    assert 'loss-review-unrecovered' not in recovered


def check_event_comparison(render, path):
    """Select the LOSS row, open its peer menu and choose G31 on a saved run."""
    with closing(sqlite3.connect(path / 'demo.sqlite3')) as db:
        settings, saved = db.execute('SELECT settings, snapshot FROM analysis_runs').fetchone()
    demo = json.loads(saved)
    times = snapshot_times(demo, settings)
    row = loss_review_key(demo, times.index(5200), 16).replace('diagnose-loss-', 'event-')
    review = ('jump-LOSS', 'events', row)
    compare = (*review, 'loss-review-compare', 'loss-compare-g31')
    metrics = ('cn0', 'doppler', 'pll-lock', 'dll-error')

    def capture(name, *taps, **options):
        name = 'u2-' + name
        screen = render(name, *taps, library='demo', **options)
        elements = json.loads((path / (name + '.tree.json')).read_bytes())['elements']
        assert sum(e.get('key') == 'cursor-time' for e in elements) == 1
        panes = {side: {e['key']: e for e in elements if e.get('key') and
                        'analysis-' + side in e['path'].split('/')[:-1]} for side in ('left', 'right')}
        return screen, panes

    def readings(pane, prn, ms):
        telemetry = demo['epochs'][times.index(ms)]['telemetry']
        sat, = [s for s in telemetry['satellites'] if s['prn'] == prn]
        expected = ['—'] * 4
        if sat['channel'] == 'Healthy':
            track, = [t for t in telemetry['tracks'] if t['prn'] == prn]
            expected = [f"{sat['cn0']:.1f}", f"{sat['doppler']:.0f}",
                        f"{track['pll_lock']:.3f}", f"{track['dll_error']:.3f}"]
        assert pane['tracking-single-prn-value']['text'] == f'G{prn:02}'
        assert pane['tracking-single-time-value']['text'] == f'{ms / 1000:g} s'
        values = [pane[f'tracking-single-{metric}-value'] for metric in metrics]
        assert [v['text'] for v in values] == expected, (prn, ms, expected, [v['text'] for v in values])
        assert max(v['rect'][0] for v in values) - min(v['rect'][0] for v in values) <= 1
        for metric, unit, value in zip(metrics, ('dB-Hz', 'Hz', '0–1', 'chips'), values):
            suffix = pane[f'tracking-single-{metric}-unit']
            assert suffix['text'] == unit and value['rect'][0] + value['rect'][2] <= suffix['rect'][0]
            assert abs(value['rect'][1] - suffix['rect'][1]) <= 1

    single, _ = capture('diagnose', *review, hover='loss-review-compare')
    assert single['loss-review-classification']['text'] == 'Confirmed loss of lock'
    capture('compare-focus', *review, focus_help='loss-review-compare',
            events=[dict(t=1.95, type='key', name='Tab')], capture_at=2.65)
    picker, _ = capture('peers', *review, 'loss-review-compare')
    visible_in(picker, 'loss-compare-g31', 'loss-compare-options')
    check_same_rects(single, picker, 'peer picker', ('tracking-single-canvas', 'loss-review-compare'))
    for name, ms, extra in [('loss', 5200, ()), ('gap', 5700, ('next-epoch',) * 5),
                            ('restored', 6400, ('loss-review-recovery',))]:
        screen, panes = capture(name, *compare, *extra)
        check_partitions(screen, name)
        assert screen['cursor-time']['text'] == f'T + {ms / 1000:.3f} s'
        readings(panes['left'], 16, ms)
        readings(panes['right'], 31, ms)
        if ms == 5200:
            assert panes['left']['tracking-single-status']['text'] == 'Confirmed loss'
        if ms == 6400:
            assert panes['left']['tracking-single-status']['text'] == 'Lock restored'
        for pane in panes.values():
            visible_in(pane, 'tracking-single-canvas', 'Tracking')
            visible_in(pane, 'tracking-single-cursor', 'tracking-single-canvas')
            x, _, w, _ = pane['tracking-single-canvas']['rect']
            expected_x = x + 7 + (w - 14) * (ms - 3200) / 5200
            assert abs(pane['tracking-single-cursor']['rect'][0] - expected_x) <= 1
    for side in ('left', 'right'):
        extra = ('analysis-pane-switcher/activate-right-pane',) if side == 'right' else ()
        # Compact layouts hide the run landmarks. Search for the same event first.
        steps = [dict(t=0.25, type='tap', key='commands'),
                 dict(t=0.65, type='type', text='confirmed-loss', every=0.035),
                 dict(t=1.35, type='key', name='Enter')]
        steps.extend(dict(t=2.0 + i * 0.6, type='tap', key=k) for i, k in enumerate((*compare[2:], *extra)))
        compact, panes = capture('compact-' + side, events=steps, capture_at=4.65, size='540x520')
        visible_in(compact, 'analysis-pane-switcher', 'analysis-dock')
        assert bool(panes['left']) != bool(panes['right'])
        readings(panes[side], 16 if side == 'left' else 31, 5200)
        pane = panes[side]
        visible_in(pane, 'tracking-single-prn-value', 'Tracking')
        visible_in(pane, 'tracking-single-cn0-value', 'Tracking')
        x, y, w, h = pane['Tracking']['rect']
        # Stop at the navigation lane, before the following correlation peak.
        nav_end = sum(pane['tracking-single-nav-value']['rect'][1::2])
        scroll = dict(t=4.7, type='scroll', x=x + 12, y=y + h / 2, dy=y + h - 36 - nav_end)
        _, scrolled = capture('compact-scroll-' + side, events=[*steps, scroll], capture_at=5.35, size='540x520')
        visible_in(scrolled[side], 'tracking-single-dll-error-value', 'Tracking')
        visible_in(scrolled[side], 'tracking-single-nav-value', 'Tracking')
        readings(scrolled[side], 16 if side == 'left' else 31, 5200)


def check_event_analysis(render, prefs, path, recording):
    library = 'event-fixture'
    with sqlite3.connect(path / 'demo.sqlite3') as db:
        source, settings, saved = db.execute('SELECT source, settings, snapshot FROM analysis_runs').fetchone()
    fixture = json.loads(saved)
    assert json.loads(source) == 'Demo', source
    check_simulated_loss(fixture, settings)
    check_simulated_review(render, fixture, settings)
    check_event_comparison(render, path)
    rate = json.loads(settings)['sample_rate_hz'] // 1000
    fixture['epochs'] = fixture['epochs'][:97]
    fixture['detection'] = None
    prns = [10] * 8 + [16] * 4 + [10, 16, 10, 16]
    messages = [f'TRK G{prn:02} ' + ('recovered' if i in (1, 3, 5, 7, 9, 11, 14, 15) else 'weak')
                for i, prn in enumerate(prns)]
    for i, epoch in enumerate(fixture['epochs']):
        epoch['start_sample'] = rate * {46: 46_999, 96: 109_662}.get(i, i * 1000)
        epoch['samples'] = rate
        events = [f'NAV G{prn:02} SF1' for prn in range(1, 12)]
        if i == 46:
            events[-1] = 'FIX Kalman 6 sats'
        if i == 95:
            events.append('TRK G16 weak')
        epoch['telemetry']['events'] = messages if i == 96 else events
    fixture['samples'] = 109_663 * rate
    write_event_replay(path, library, (source, settings, fixture['samples'], 0, 0, json.dumps(fixture)))
    offset = 96 * 11 + 1
    groups = check_end_events(render, library, fixture['epochs'][-1], offset)
    filtered = ('view-tracking', 'tracking-prn-g03', 'last-epoch', 'events',
                'event-type-filter', 'event-type-filter-trk', 'event-satellite-filter', 'event-satellite-filter-g16')
    frame = render('event-filtered', *filtered, library=library)
    assert f'event-{groups["G10"]}' not in frame and f'event-{groups["G16"]}' in frame
    assert frame['event-range']['text'] == '1–2 of 2 groups · 7 events'
    assert frame['clear-prn']['label'].endswith('G03') and frame['inspector-prn']['text'] == 'G03'
    empty = render('event-filter-no-matches', *filtered, 'event-type-filter', 'event-type-filter-fix', library=library)
    assert empty['event-no-matches']['text'] == 'No matching events' and 'event-rows' not in empty
    assert empty['clear-prn']['label'].endswith('G03') and empty['cursor-time']['text'] == 'T + 109.662 s'
    previous = render('event-filter-previous', *filtered, 'prev-event', library=library)
    assert previous['cursor-time']['text'] == 'T + 95.000 s'
    returned = render('event-filter-next', *filtered, 'prev-event', 'next-event', library=library)
    assert returned['cursor-time']['text'] == 'T + 109.662 s'
    hopped = render('event-filter-jump', *filtered, f'event-{groups["G16"]}', library=library)
    assert hopped['cursor-time']['text'] == 'T + 109.662 s' and 'event-list' not in hopped
    assert hopped['clear-prn']['label'].endswith('G16') and hopped['inspector-prn']['text'] == 'G16'

    # Rune types a character every 35 ms. Leave a full frame after the last digit.
    typed = [dict(t=1.03, type='type', text='46.999', every=0.035),
             dict(t=1.30, type='key', name='Enter')]
    first = 46 * 11
    for size in ('1568x900', '540x520'):
        if size == '540x520':
            prefs('event-language-zh', 'language-zh', library=library)
        name = 'event-fix-' + size
        jump = render(name, 'events', 'jump-seconds', events=typed, size=size, library=library)
        assert jump['cursor-time']['text'] == 'T + 46.999 s'
        assert jump[f'event-types-{first + 10}']['text'] == 'FIX ×1'
        visible_in(jump, f'event-{first + 10}', 'event-rows')
        assert len([key for key in jump if re.fullmatch(r'event-\d+', key)]) == 120
        assert jump['jump-seconds']['focused']
        x, y, w, h = jump['event-rows']['rect']
        pitch = jump[f'event-{first + 1}']['rect'][1] - jump[f'event-{first}']['rect'][1]
        middle = min((key for key in jump if re.fullmatch(r'event-\d+', key)),
                     key=lambda key: abs(jump[key]['rect'][1] + pitch / 2 - (y + h / 2)))
        target = int(middle.removeprefix('event-')) + 20
        scroll = dict(t=1.5, type='scroll', x=x + w / 2, y=y + h / 2, dy=-20 * pitch)
        scrolled = render(name + '-scroll', 'events', 'jump-seconds', events=[*typed, scroll], size=size, library=library)
        visible_in(scrolled, f'event-{target}', 'event-rows')
        assert scrolled['jump-seconds']['focused'] and scrolled['cursor-time']['text'] == 'T + 46.999 s'
        check_same_rects(jump, scrolled, name, ('jump-seconds', 'event-filters', 'timeline-panel'))
        if size == '540x520':
            assert jump['event-type-filter']['label'] == '按事件类型筛选'
            assert jump['event-satellite-filter']['label'] == '按卫星筛选'
            assert jump['event-raw-order']['label'] == '原始顺序'

    if recording is not None:
        record, run = recording
        write_event_replay(path, 'event-recording', record)
        endpoint = f'{snapshot_times(run, record[1])[-1] / 1000:.3f} s'
        real_groups = check_end_events(render, 'event-recording', run['epochs'][-1],
                                       sum(len(epoch['telemetry']['events']) for epoch in run['epochs'][:-1]), endpoint)
        last = render('event-recording-jump', 'last-epoch', 'events', f'event-{real_groups["G16"]}',
                      library='event-recording')
        assert last['cursor-time']['text'] == f'T + {endpoint}' and 'event-list' not in last
        assert last['inspector-prn']['text'] == 'G16' and last['inspector-time']['text'] == endpoint
        check_loss_review(render, path, recording)


def has_input_estimate(path, name):
    elements = json.loads((path / (name + '.tree.json')).read_bytes())['elements']
    return any(e.get('text') in ('Expected input', '预计读取') and '/draft-check/' in e['path']
               for e in elements)


def check_signal_configuration(render, path, release):
    """Compare native controls with the L1 C/A layout, including at minimum dock width."""
    def labeled_choice(view, group, expected):
        label = group + '-label'
        visible_in(view, label, 'draft-scroll')
        visible_in(view, group, 'draft-scroll')
        x, y, w, h = view[group]['rect']
        lx, ly, lw, lh = view[label]['rect']
        left, _, width, _ = view['config-row-prn']['rect']
        assert view[label]['text'] == expected and view[label]['textStyle']['weight'] == 400
        assert abs(lx-left) < .5 and lx+lw < x and abs(ly+lh/2-y-h/2) < .5, (group, lx, ly, x, y)
        assert abs(x+w-left-width) < .5 and not view[label].get('textCut'), group

    def compact_choices(view, group, keys):
        labeled_choice(view, group, '模式' if lang == 'zh' else 'Mode')
        x, _, w, _ = view[group]['rect']
        for key in keys:
            visible_in(view, key, group)
            assert view[key]['role'] == 'radio' and view[key]['focusable'], key
        # Keep both insets tight and line up with the layout and encoding choices.
        right = max(sum(view[key]['rect'][::2]) for key in keys)
        assert abs(view[keys[0]]['rect'][0] - x - 2) < 0.5 and abs(x + w - right - 2) < 0.5, (group, x, w, right)
        for key in ('layout-real', 'format-int16'):
            if key in view:
                assert abs(right - sum(view[key]['rect'][::2])) < 0.5, (group, key)

    def week_controls(view):
        title = '周号来源' if lang == 'zh' else 'Week source'
        date, manual = 'config-recording-date', 'config-gps-week-reference'
        assert view['week-source-value']['text'] == ('自动识别' if lang == 'zh' else 'Auto')
        assert date not in view and manual not in view and 'reference-week-preview' not in view
        x, y, w, h = view['draft-scroll']['rect']
        start = .6 + len(taps) * .55

        def exercise(name, *actions):
            events = [dict(t=start, type='scroll', x=x+w/2, y=y+h/2, dy=y+16-view['week-source']['rect'][1])]
            for i, action in enumerate(actions, 1):
                event = dict(type='tap', key=action) if isinstance(action, str) else action
                events.append(dict(t=start+.55*i, **event))
            result = render(case+'-week-'+name, *taps, events=events, capture_at=events[-1]['t']+.8, **options)
            labeled_choice(result, 'week-source', title)
            assert not result['week-source-value'].get('textCut')
            return result

        opened = exercise('menu', 'week-source')
        visible_in(opened, 'week-source-menu', 'configuration-dock')
        assert opened['week-source-auto']['focused']
        for key in ('week-source-auto', 'week-source-date', 'week-source-manual'):
            visible_in(opened, key, 'week-source-menu')
            assert opened[key]['role'] == 'menuitemradio' and opened[key]['description']
        entered = exercise('manual', 'week-source', 'week-source-manual')
        visible_in(entered, manual, 'draft-scroll')
        assert date not in entered and entered[manual]['rect'][::2] == view['config-prn']['rect'][::2]
        assert entered['week-source']['focused'] and entered[manual]['help'] == entered[manual]['description']
        keys = ['week-source', dict(type='key', name='Down'), dict(type='key', name='Enter'), date]
        empty = exercise('cancel-empty', *keys, 'pick-recording-date', dict(type='key', name='Escape'))
        assert not empty[date].get('text') and 'reference-week-preview' not in empty
        assert 'recording-calendar' not in empty and empty['pick-recording-date']['focused']
        invalid = exercise('invalid', *keys, dict(type='type', text='2026-02-29'))
        assert 'draft-error' in invalid and 'reference-week-preview' not in invalid
        assert '1980-01-06' in invalid['draft-error']['text'] and not invalid['draft-error'].get('textCut')
        keys.extend([dict(type='type', text='2026-08-01'), 'pick-recording-date'])
        calendar = exercise('calendar', *keys)
        visible_in(calendar, 'recording-calendar', 'configuration-dock')
        assert calendar['calendar-2026-08-01']['focused'] and calendar['calendar-month']['text'] == '2026-08'
        for day in range(1, 32):
            visible_in(calendar, f'calendar-2026-08-{day:02}', 'recording-calendar')
        for action in ('Escape', 'Enter'):
            result = exercise(action, *keys, dict(type='key', name='Left'), dict(type='key', name=action))
            assert 'recording-calendar' not in result and result['pick-recording-date']['focused']
            assert result[date]['text'] == ('2026-08-01' if action == 'Escape' else '2026-07-31')
            assert manual not in result and 'draft-error' not in result and not result[date].get('textCut')
            visible_in(result, 'reference-week-preview', 'draft-scroll')

    modes = ('l2c-positioning', 'l2c-cm-diagnostic')
    policies = ('l5-policy-strict', 'l5-policy-research', 'l5-policy-l1-reference')
    inputs = ['sample-rate', 'intermediate-frequency', 'duration']
    search = ['prn', 'integration', 'threshold', 'doppler-max', 'doppler-step', 'cold-interval-ms',
              'reacquisition-interval-ms', 'prns-per-scan']
    toggles = ['carrier-aiding', 'hatch', 'kalman', 'raim', 'average-doppler',
               'parallel-acquisition', 'parallel-tracking']
    bands = {'l1ca': 'GPS L1 C/A', 'l1c': 'GPS-L1C', 'b1i': 'BDS-B1I', 'l2c': 'GPS-L2C', 'l5': 'GPS-L5'}
    defaults = {
        'l1c': (10230, 20, 16, 5000, 50, 200, 200, 32, 0.18, 0.6, 100, 1),
        'b1i': (6250, 2, 16, 6000, 500, 200, 200, 63, 0.18, 0.6, 100, 1),
        'l2c': (10230, 40, 15, 5000, 25, 11520, 320, 32, 0.09, 0.52, 1, 0.06),
        'l5': (30690, 12, 3.4, 5000, 500, 5000, 1000, 32, 0.32, 0.32, 1, 1),
    }
    for width, height in [(540, 520), (1080, 520), (1568, 900)]:
        for lang, seed in [('en', 1080), ('zh', 1081)]:
            options = dict(library=f'inspector-{seed}', size=f'{width}x{height}')
            edit = ('nav-runs', 'new-analysis') if width < COMPACT_WIDTH else ('new-analysis',)
            name = f'config-{width}-{lang}'
            base = render(name+'-l1ca', *edit, **options)
            for band, title in bands.items():
                ca = band == 'l1ca'
                cnav = band in ('l2c', 'l5')
                case = name+'-'+band
                taps = edit if ca else (*edit, 'signal-'+band)
                screen = base if ca else render(case, *taps, **options)
                panel = screen[band+'-configuration']
                assert panel['role'] == 'group' and panel['label'] == title and not panel.get('text'), case
                assert panel['rect'][1] == screen['config-section-input']['rect'][1], case
                check_same_rects(base, screen, case, ['signal-selector', 'config-section-input',
                    'layout-iq', 'layout-real', 'format-int8', 'format-int16', *('config-'+k for k in inputs)])
                selection(screen, 'signal-'+band)
                visible_in(screen, 'start-analysis', 'draft-footer')
                sections = ['input', 'acquisition', 'tracking', 'pvt', 'rinex' if ca else 'navigation', 'processing']
                headings = [screen['config-section-'+k] for k in sections]
                assert all(h['expanded'] and h['focusable'] and h['rect'][::2] == panel['rect'][::2] for h in headings)
                assert all(a['rect'][1] < b['rect'][1] for a, b in zip(headings, headings[1:]))
                for group, fields in [('input', inputs), ('acquisition', search)]:
                    for field in fields:
                        key = 'config-'+field
                        item = screen[key]
                        assert f'config-content-{group}/' in item['path'] and item['rect'][::2] == base[key]['rect'][::2]
                        assert item['rect'][1] - screen['config-section-'+group]['rect'][1] == (
                            base[key]['rect'][1] - base['config-section-'+group]['rect'][1]), (case, key)
                if release >= (0, 8, 9):
                    elements = json.loads((path / (case + '.tree.json')).read_bytes())['elements']
                    labels = [e for e in elements if '/config-row-' in e['path'] and 'text' in e and not e.get('key')]
                    assert labels and all(e['rect'][3] == 16 and not e.get('textCut') for e in labels), case
                    cn0_units = [e for e in labels if e['text'] == 'dB-Hz']
                    assert len(cn0_units) == (2 if cnav else 1), case
                    assert all(e['rect'][2] == 35 and e['textStyle']['size'] == 11.5 for e in cn0_units), case
                for key, row in screen.items():
                    if key.startswith('config-row-'):
                        box = screen[key.replace('config-row-', 'config-')]
                        assert row['rect'][::2] == base['config-row-prn']['rect'][::2], (case, key)
                        assert box['rect'][::2] == base['config-prn']['rect'][::2] and box['focusable'] and box['label']
                        assert not box.get('textCut') and box.get('help') and box['help'] == box['description'], (case, key)
                        if release >= (0, 8, 9):
                            assert row['rect'][3] == 28 and box['rect'][2:] == [76, 28] and box['radius'] == 6, (case, key)
                            if key in ('config-row-min-cn0', 'config-row-range-cn0'):
                                assert box['label'].endswith('(dB-Hz)'), (case, key, box['label'])
                for key in toggles:
                    toggle = screen['config-'+key]
                    assert toggle['role'] == 'switch' and toggle['focusable'] and toggle['label']
                    assert toggle['rect'][::2] == base['config-'+key]['rect'][::2], (case, key)
                    if not ca:
                        x, _, w, _ = screen[key+'-track']['rect']
                        tx, _, tw, _ = screen[key+'-thumb']['rect']
                        expected = key != 'kalman' and (not cnav or key not in ('hatch', 'average-doppler'))
                        assert (tx + tw/2 > x + w/2) == expected, (case, key)
                if ca:
                    week_controls(screen)
                    continue
                assert not {'week-source', 'config-recording-date', 'config-gps-week-reference'}.intersection(screen)
                assert 'config-integer-ms' not in screen and 'config-rinex-adjacent' not in screen
                selection(screen, 'profile-off')
                values = dict(zip(['sample-rate', *search[1:], 'code-gain', 'carrier-gain', 'cn0-samples', 'cn0-alpha'],
                                  defaults[band], strict=True))
                values.update({'duration': 0, 'intermediate-frequency': 0, 'prn': 0, 'min-cn0': 0,
                               'tracking-power': 6, 'pvt-output-rate-ms': 200})
                bounds = {'tracking-power': '6–100 ×'}
                if cnav:
                    fifth = band == 'l5'
                    gate = 'confirmation' if fifth else 'loss-periods'
                    assert 'snapshot-'+gate in screen and 'config-'+gate not in screen
                    values.update({'tap-radius': 1, 'coherence': 0.3 if fifth else 0.6, 'loss-periods' if fifth else 'confirmation': 3,
                                   'range-cn0': 25, 'fix-satellites': 4, 'velocity-residual': 10})
                    bounds.update({'range-cn0': '25–60 dB-Hz', 'fix-satellites': '4–32', 'velocity-residual': '0.01–10 m/s',
                                   'doppler-max': '500–10000' if fifth else '25–10000', 'threshold': '3.4–100' if fifth else '15–100',
                                   'cold-interval-ms': '1000–60000' if fifth else '160–60000'})
                    assert '20 ms' in screen['signal-timing']['text']
                    if fifth:
                        title = 'L5 健康检查策略' if lang == 'zh' else 'L5 health policy'
                        labeled_choice(screen, 'l5-policy', title)
                        assert screen['l5-policy']['role'] == 'button' and not screen['l5-policy']['expanded']
                        assert screen['l5-policy-value']['text'] == ('严格' if lang == 'zh' else 'Strict')
                        assert 'l5-policy-menu' not in screen and 'l5-research-warning' not in screen
                        assert 'MT10' in screen['l5-policy-description']['text']
                        opened = render(case+'-menu', *taps, 'l5-policy', **options)
                        visible_in(opened, 'l5-policy-menu', 'configuration-dock')
                        assert opened['l5-policy']['expanded'] and opened['l5-policy-menu']['role'] == 'menu'
                        assert opened[policies[0]]['focused'] and opened['signal-l2c']['inert']
                        for policy in policies:
                            visible_in(opened, policy, 'l5-policy-menu')
                            assert opened[policy]['role'] == 'menuitemradio' and opened[policy]['focusable']
                        for policy in policies[1:]:
                            changed = render(case+'-'+policy, *taps, 'l5-policy', policy, **options)
                            labeled_choice(changed, 'l5-policy', title)
                            assert 'l5-policy-menu' not in changed and changed['l5-policy']['focused']
                            assert changed['l5-policy-value']['text'] == opened[policy]['label']
                            assert changed['l5-policy-description']['text'] == opened[policy]['description']
                            assert 'l5-research-warning' in changed
                        for action in ('Escape', 'Enter'):
                            at = .55 * (len(taps) + 1) + .25
                            events = [dict(type='key', t=at, name='Down'), dict(type='key', t=at+.25, name=action)]
                            closed = render(case+'-'+action, *taps, 'l5-policy', events=events, capture_at=at+1, **options)
                            selected = policies[int(action == 'Enter')]
                            assert 'l5-policy-menu' not in closed and closed['l5-policy']['focused']
                            assert closed['l5-policy-value']['text'] == opened[selected]['label']
                    else:
                        compact_choices(screen, 'l2c-mode', modes)
                        selection(screen, 'l2c-positioning')
                        assert all(k in screen['l2c-mode']['help'] for k in ('CM', 'CL'))
                else:
                    values.update({'spacing-chips': 0.25 if band == 'b1i' else 0.1, 'min-pll-lock': 0,
                                   'confirmation': 4, 'loss-periods': 3})
                    bounds.update({'prn': 'C01–C63' if band == 'b1i' else 'G01–G32', 'threshold': '8–100'})
                for field, v in values.items():
                    box = screen['config-'+field]
                    assert box['text'] == str(v) and bounds.get(field, '') in box['help'], (case, field, box)
                x, y, w, h = screen['draft-scroll']['rect']
                for section, keys in [('search', ['config-threshold', 'config-doppler-max', 'config-cold-interval-ms']),
                                      ('tracking', ['config-tracking-power', 'profile-one', 'profile-wide', 'profile-description', 'config-carrier-aiding']),
                                      ('pvt', ['config-pvt-output-rate-ms', 'config-kalman', 'config-average-doppler']),
                                      ('tail', ['signal-timing', 'config-parallel-acquisition', 'config-parallel-tracking'])]:
                    if width == 1080 and section != 'tail':
                        continue
                    if section == 'pvt' and cnav:
                        keys.extend(['config-range-cn0', 'config-fix-satellites', 'config-velocity-residual'])
                    dy = y+6-screen[keys[0]]['rect'][1] if section != 'tail' else -5000
                    scroll = dict(t=.6+len(taps)*.55, type='scroll', x=x+w/2, y=y+h/2, dy=dy)
                    view = render(case+'-'+section, *taps, events=[scroll], capture_at=scroll['t']+1, **options)
                    check_same_rects(screen, view, case, ['draft-scroll', 'draft-footer', 'start-analysis'])
                    for key in keys:
                        visible_in(view, key, 'draft-scroll')
                        assert not view[key].get('textCut'), (case, key)
                folded = render(case+'-folded', *taps, 'config-section-input', **options)
                assert not folded['config-section-input']['expanded'] and 'config-sample-rate' not in folded
                assert folded['config-prn']['text'] == screen['config-prn']['text'] and folded['config-section-acquisition']['expanded']
                if band == 'l2c' and height == 900:
                    cm = render(case+'-cm', *taps, 'l2c-cm-diagnostic', **options)
                    compact_choices(cm, 'l2c-mode', modes)
                    selection(cm, 'l2c-cm-diagnostic')
                    assert 'cm-configuration' in cm and 'config-prn' in cm and 'config-section-tracking' not in cm
                    back = render(case+'-back', *taps, 'l2c-cm-diagnostic', 'l2c-positioning', **options)
                    selection(back, 'l2c-positioning')
                    check_same_rects(screen, back, case,
                                     ['config-prn', 'config-section-input', 'config-code-gain', 'l2c-mode', *modes])


def check_inspector(render, path, quality, release):
    tuning = release >= (0, 8, 7)
    parity = release >= (0, 8, 8)
    # A completed playback uses the same shell as preview and exposes the saved settings on demand.
    dock = {'configuration-dock', 'configuration-panel'}
    tabs = {'inspector-tab', 'configuration-tab', 'inspector-pin'}
    before = render('replay-inspector', library='demo')
    assert before['run-status']['text'].startswith('Replay')
    assert dock | tabs | {'inspector-time', 'inspector-run-id'} <= before.keys()
    assert before['inspector-time']['text'] == '4.000 s'
    assert before['receiver-status']['text'] == 'Epoch 41 / 120'
    assert not {'inspector-epoch', 'inspector-locked', 'inspector-events', 'inspector-pvt-age'} & before.keys()
    assert not before['inspector-position-toggle']['expanded'] and before['inspector-pvt-kind']['text'] == 'Simulated'
    assert before['inspector-run-id']['text'].startswith('#')
    examples = {'reference-iq', 'synthetic-iq', 'demo-observations'}
    assert not (examples | {'config-section-input'}) & before.keys()
    for key in tabs:
        assert '/configuration-dock/' in before[key]['path'], (key, before[key]['path'])
        visible_in(before, key, 'configuration-dock')
    config = render('replay-configuration', 'configuration-tab', library='demo')
    assert dock | tabs | examples | {'config-section-input', 'snapshot-source'} <= config.keys()
    assert 'inspector-time' not in config and 'open-iq' not in config
    check_same_rects(before, config, 'configuration tab',
                     ('configuration-dock', 'inspector-tabs', 'analysis-dock', 'timeline-panel'))

    track = ('configuration-tab', 'inspector-tab', 'view-tracking', 'tracking-prn-g16')
    pinned = (*track, 'inspector-pin', 'tracking-prn-g31', 'next-epoch')
    held = render('replay-inspector-pinned', *pinned, library='demo')
    assert held['inspector-pin']['label'] == 'Unpin inspector'
    assert held['inspector-epoch']['text'] == '41 / 120' and held['inspector-locked']['text'] == '8'
    assert held['receiver-status']['text'] == 'Epoch 42 / 120'
    assert held['inspector-position-toggle']['expanded'] and held['inspector-pdop']['text'] == '1.87'
    assert held['inspector-time']['text'] == '4.000 s' and held['inspector-prn']['text'] == 'G16'
    assert held['cursor-time']['text'] == 'T + 4.100 s' and held['clear-prn']['label'].endswith('G31')
    assert 'config-section-input' not in held
    resumed = render('replay-inspector-unpinned', *pinned, 'configuration-tab', 'inspector-tab',
                     'inspector-pin', library='demo')
    assert resumed['inspector-pin']['label'] == 'Pin inspector snapshot'
    assert resumed['inspector-time']['text'] == '4.100 s' and resumed['inspector-prn']['text'] == 'G31'
    assert resumed['cursor-time']['text'] == 'T + 4.100 s'
    assert not {'inspector-epoch', 'inspector-locked'} & resumed.keys()
    loss = render('inspector-loss', 'jump-LOSS', 'inspector-satellite-toggle', library='demo')
    assert loss['inspector-time']['text'] == '5.200 s' and loss['inspector-channel']['text'] == 'Lost'
    assert 'inspector-cn0' not in loss and loss['inspector-events-toggle']['expanded']
    visible_in(loss, 'inspector-event-0', 'inspector-scroll')
    draft = render('draft-after-inspector-pin', *track, 'inspector-pin', 'new-analysis', library='demo')
    assert dock | {'config-section-input', 'save-settings', 'choose-data'} <= draft.keys()
    assert 'open-iq' not in draft
    assert not tabs & draft.keys() and 'inspector-time' not in draft

    folded = render('inspector-folded', *pinned, 'inspector-satellite-toggle', 'configuration-tab',
                    'inspector-tab', library='demo')
    assert not folded['inspector-satellite-toggle']['expanded'] and 'inspector-cn0' not in folded
    assert folded['inspector-navigation-toggle']['expanded'] and 'inspector-nav-state' in folded
    for key in ('inspector-prn', 'inspector-channel', 'inspector-time', 'cursor-time'):
        assert folded[key]['text'] == held[key]['text']
    check_same_rects(held, folded, 'folded satellite', tabs | {'configuration-header', 'inspector-prn'})

    # Use fresh copies so each render starts with the same saved run and focus.
    for width, height, language, scheme in [(540, 520, 'zh-Hans', 'Light'), (1079, 760, 'English', 'Dark'),
                                            (1080, 760, 'English', 'Light'), (1081, 760, 'zh-Hans', 'Dark'),
                                            (1568, 900, 'English', 'Dark')]:
        library = f'inspector-{width}'
        seed = path / (library + '.sqlite3')
        copy_replay_fixture(path / 'demo.sqlite3', seed)
        with closing(sqlite3.connect(seed)) as db, db:
            db.executemany('INSERT OR REPLACE INTO workbench_preferences(name,value) VALUES(?,?)', [
                ('interface', json.dumps(dict(language=language, scheme=scheme))),
                ('layout', json.dumps([True, True, False, 238, 250]))])
        options = dict(library=library, size=f'{width}x{height}')
        show = ('nav-config',) if width < 1080 else ()
        edit = ('nav-runs', 'new-analysis') if width < 1080 else ('new-analysis',)
        inspect = ('view-tracking', 'tracking-prn-g16', *show, 'inspector-pin')
        overview = render(library + '-overview', *show, **options)
        # In a stacked overview the position table is below the fold.
        assert overview['inspector-position-toggle']['expanded'] == (width != 1568), width
        assert ('inspector-latitude' in overview) == (width != 1568), width
        assert 'inspector-pvt-kind' in overview and 'inspector-epoch' not in overview
        assert ('inspector-locked' in overview) == (width < COMPACT_WIDTH)
        for pane, actions, first, last in [
                ('inspector', inspect, 'inspector-time', 'inspector-pdop'),
                ('snapshot', (*show, 'configuration-tab'), 'snapshot-sample-rate', 'snapshot-parallel-tracking'),
                ('draft', edit, 'signal-selector', 'config-parallel-tracking')]:
            name = f'{library}-{pane}'
            start = render(name, *actions, **options)
            viewport = pane + '-scroll'
            x, y, w, h = start[viewport]['rect']
            assert w == (width if width < 1080 else 250), (name, w)
            visible_in(start, first, viewport)
            fixed = {'configuration-header', 'configuration-dock', viewport, 'config-mode'}
            if pane == 'draft':
                fixed |= {'draft-footer', 'draft-source', 'start-analysis'} | examples
                assert start['config-row-prn']['rect'][3] == start['config-prn']['rect'][3]
                assert 'signal-l2cm' not in start and 'l2c-mode' not in start
                for key in ('signal-l1ca', 'signal-l1c', 'signal-l2c', 'signal-l5', 'signal-b1i'):
                    visible_in(start, key, 'signal-selector')
                    _, sy, _, sh = start[first]['rect']
                    _, ky, _, kh = start[key]['rect']
                    inset = 2 if quality else 0
                    assert (ky, kh) == (sy + inset, sh - 2 * inset), (name, key)
                    if quality:
                        assert kh == 24 and start[key]['role'] == 'radio', (name, key)
                    assert start[key]['label'] == start[key]['help']
                assert not start['start-analysis']['focusable']
            else:
                fixed |= tabs | {'copy-config', 'rerun', 'inspector-run-id'}
            for key in fixed:
                visible_in(start, key, 'configuration-dock')
            scroll = dict(t=.6 + len(actions) * .55, type='scroll', x=x + w / 2, y=y + h / 2, dy=-2000)
            end = render(name + '-scrolled', *actions, events=[scroll], capture_at=scroll['t'] + 1, **options)
            check_same_rects(start, end, name, fixed)
            if pane == 'inspector' and start['inspector-panel']['rect'][3] <= h + TOLERANCE:
                check_same_rects(start, end, name, (first, last))
            else:
                assert end[first]['rect'][1] < start[first]['rect'][1], name
            visible_in(end, last, viewport)
            if pane == 'inspector':
                assert 'inspector-events-toggle' not in end and end[last]['text'] == '1.87'
                assert end['inspector-prn']['text'] == 'G16' and end[first]['text'] == '4.000 s'
                assert end['inspector-nav-state']['rect'][3] <= 17
            elif pane == 'draft':
                assert end[last]['role'] == 'switch' and end[last]['focusable']

    limits_by_field = {'tracking-power': ('6', '6–100 ×'), 'range-cn0': ('25', '25–60 dB-Hz'),
                       'fix-satellites': ('4', '4–32'), 'velocity-residual': ('10', '0.01–10 m/s')}
    assert all('config-' + f not in draft for f in limits_by_field)
    if parity:
        check_signal_configuration(render, path, release)
    for width, edit in [] if parity else [(540, ('nav-runs', 'new-analysis')), (1080, ('new-analysis',))]:
        for steps, panel in [(('signal-l2c',), 'l2c-configuration'),
                             (('signal-l2c', 'l2c-cm-diagnostic'), 'cm-configuration'),
                             (('signal-l2c', 'l2c-cm-diagnostic', 'l2c-positioning'), 'l2c-configuration'),
                             (('signal-l5',), 'l5-configuration')]:
            other = render(f'draft-{width}-{steps[-1]}', *edit, *steps,
                           library=f'inspector-{width}', size=f'{width}x520')
            visible_in(other, panel, 'draft-scroll')
            visible_in(other, 'start-analysis', 'draft-footer')
            cm = panel == 'cm-configuration'
            assert ('config-prn' in other) == (cm or tuning) and 'signal-l2cm' not in other
            fields = ('doppler-max', 'threshold', 'cold-interval-ms')
            if cm:
                assert all('config-' + field not in other for field in (*fields, *limits_by_field))
            else:
                l5 = panel == 'l5-configuration'
                defaults = ('5000', '3.4', '5000') if l5 else ('5000', '15', '11520')
                limits = ('500–10000', '3.4–100', '1000–60000') if l5 else ('25–10000', '15–100', '160–60000')
                search_view = other
                if tuning:
                    for field, value in {'duration': '0', 'prn': '0', 'integration': '12' if l5 else '40',
                                         'doppler-step': '500' if l5 else '25', 'tap-radius': '1',
                                         'reacquisition-interval-ms': '1000' if l5 else '320',
                                         'code-gain': '0.32' if l5 else '0.09', 'carrier-gain': '0.32' if l5 else '0.52',
                                         'cn0-alpha': '1' if l5 else '0.06'}.items():
                        editor = other['config-' + field]
                        assert editor['focusable'] and editor['text'] == value and editor['label'], field
                        assert other['range-' + field]['text']
                    x, y, w, h = other['draft-scroll']['rect']
                    scroll = dict(t=.6 + len(edit + steps) * .55, type='scroll', x=x + w/2, y=y + h/2,
                                  dy=y + 16 - other['config-doppler-max']['rect'][1])
                    search_view = render(f'draft-{width}-{steps[-1]}-grid', *edit, *steps, events=[scroll],
                                         capture_at=scroll['t'] + 1, library=f'inspector-{width}', size=f'{width}x520')
                for field, value, limit in zip(fields, defaults, limits):
                    key = 'config-' + field
                    visible_in(search_view, key, 'draft-scroll')
                    visible_in(search_view, 'range-' + field, 'draft-scroll')
                    assert other[key]['focusable'] and other[key]['text'] == value
                    assert limit in other['range-' + field]['text']
                assert ('config-doppler-step' in other) == tuning
                if tuning:
                    extra = {'sample-rate': '30690' if l5 else '10230', 'intermediate-frequency': '0',
                             'prns-per-scan': '32', 'cn0-samples': '1', 'min-cn0': '0',
                             'coherence': '0.3' if l5 else '0.6', 'pvt-output-rate-ms': '200',
                             'loss-periods' if l5 else 'confirmation': '3'}
                    for field, value in extra.items():
                        editor = other['config-' + field]
                        assert editor['focusable'] and editor['text'] == value and editor['label'], field
                        assert other['range-' + field]['text']
                    fixed_gate = 'confirmation' if l5 else 'loss-periods'
                    assert 'snapshot-' + fixed_gate in other and 'config-' + fixed_gate not in other
                    for key in ('layout-iq', 'layout-real', 'format-int8', 'format-int16'):
                        assert other[key]['focusable'], key
                    selection(other, 'profile-off')
                    for key, default in [('hatch', False), ('kalman', False), ('carrier-aiding', True), ('raim', True), ('average-doppler', False),
                                         ('parallel-acquisition', True), ('parallel-tracking', True)]:
                        toggle = other['config-' + key]
                        # Rune's rendered tree omits the checked state. Verify the
                        # actual switch thumb against the midpoint of its track.
                        x, _, w, _ = other[key+'-track']['rect']
                        tx, _, tw, _ = other[key+'-thumb']['rect']
                        assert toggle['role'] == 'switch' and toggle['focusable'] and toggle['label'], key
                        assert (tx + tw / 2 > x + w / 2) == default, key
                    assert 'config-integer-ms' not in other and 'config-rinex-adjacent' not in other
                else:
                    assert 'cnav-output' in other and 'config-sample-rate' not in other and 'config-pvt-output-rate-ms' not in other
                if len(steps) == 1:
                    x, y, w, h = other['draft-scroll']['rect']
                    scroll = dict(t=.6 + len(edit + steps) * .55, type='scroll', x=x + w / 2, y=y + h / 2, dy=-5000)
                    case = f'draft-{width}-{steps[-1]}-timing'
                    end = render(case, *edit, *steps, events=[scroll], capture_at=scroll['t'] + 1,
                                 library=f'inspector-{width}', size=f'{width}x520')
                    check_same_rects(other, end, case, ('draft-scroll', 'draft-footer', 'start-analysis'))
                    if not tuning:
                        visible_in(end, 'cnav-output', 'draft-scroll')
                    if quality:
                        for key in ('cnav-timing', 'cnav-loops'):
                            visible_in(end, key, 'draft-scroll')
                            assert not end[key].get('textCut')
                        assert '20 ms' in end['cnav-timing']['text'] and ('20 ms' if tuning else '1 ms') in end['cnav-loops']['text']
                        dy = y + 32 - other['config-range-cn0' if tuning else 'config-tracking-power']['rect'][1]
                        middle = render(case + '-quality', *edit, *steps, events=[dict(scroll, dy=dy)],
                                        capture_at=scroll['t'] + 1, library=f'inspector-{width}', size=f'{width}x520')
                        check_same_rects(other, middle, case, ('draft-scroll', 'draft-footer', 'start-analysis'))
                        if tuning:
                            dy = y + 16 - other['config-tracking-power']['rect'][1]
                            tracking = render(case + '-tracking', *edit, *steps, events=[dict(scroll, dy=dy)],
                                              capture_at=scroll['t']+1, library=f'inspector-{width}', size=f'{width}x520')
                            for key in ('profile-one', 'profile-wide', 'profile-description', 'config-carrier-aiding'):
                                visible_in(tracking, key, 'draft-scroll')
                        for field, (value, bounds) in limits_by_field.items():
                            view = tracking if tuning and field == 'tracking-power' else middle
                            editor = view['config-' + field]
                            assert editor['focusable'] and editor['text'] == value and editor['label']
                            assert bounds in view['range-' + field]['text']
                            assert editor['rect'][3] == view['config-row-' + field]['rect'][3], field
                            for prefix in ('config-', 'range-'):
                                visible_in(view, prefix + field, 'draft-scroll')
                                assert not view[prefix + field].get('textCut')
                    elements = json.loads((path / (case + '.tree.json')).read_bytes())['elements']
                    fixed = ['30.69 Msps' if l5 else '10.23 Msps']
                    if not tuning:
                        fixed.append('200 ms')
                        fixed.append('500 Hz' if l5 else '25 Hz')
                    for value in fixed:
                        item, = (e for e in elements if 'draft-scroll/' in e['path'] and e.get('text') == value)
                        visible_in(dict(end, fixed=item), 'fixed', 'draft-scroll')
            if panel != 'l5-configuration':
                selection(other, 'signal-l2c')
                selection(other, 'l2c-cm-diagnostic' if cm else 'l2c-positioning')
                assert choice_surface(other, 'l2c-positioning' if cm else 'l2c-cm-diagnostic')['fill'] == '#00000000'
                for k in ('l2c-positioning', 'l2c-cm-diagnostic', 'l2c-components'):
                    visible_in(other, k, 'draft-scroll')
                assert all(k in other['l2c-components']['text'] for k in ('CM', 'CL'))
            else:
                assert 'l2c-mode' not in other
            assert not examples & other.keys()

    raw = path / ('north-station-' + '采样-' * 12 + '20261223.dat')
    raw.write_bytes(bytes(2048))
    drop = dict(t=.25, drop_files={'paths': [str(raw)], 'at': [650, 250]})
    options = dict(library='inspector-1080', size='1080x520')
    for band in ('l2c', 'l5'):
        grid_scroll = [dict(t=1.0, type='scroll', x=950, y=290, dy=-270 if parity else -440)] if tuning else []
        invalid_search = render('draft-invalid-' + band, events=[drop,
            dict(t=.8, type='tap', key='signal-' + band), *grid_scroll, dict(t=1.3, type='tap', key='config-doppler-max'),
            dict(t=1.5, type='key', name='a', cmd=True), dict(t=1.7, type='type', text='501')],
            capture_at=2.5, **options)
        assert not invalid_search['start-analysis']['focusable']
        assert 'Doppler' in invalid_search['draft-error']['text']
        assert invalid_search['run-sample-rate']['text'] == ('10.230 Msps' if band == 'l2c' else '30.690 Msps')
        visible_in(invalid_search, 'draft-error', 'draft-footer')
        if quality:
            seed = 'inspector-1081' if band == 'l5' else 'inspector-1080'
            choose = [drop, dict(t=.8, type='tap', key='signal-' + band)]
            ready = render('draft-limits-' + band, events=choose, capture_at=1.6, library=seed)
            assert ready['start-analysis']['focusable'] and ready['save-settings']['focusable']
            for key in ('draft-cnav-input', 'draft-cnav-quality'):
                visible_in(ready, key, 'empty-analysis')
            x, y, w, _ = ready['draft-cnav-input']['rect']
            right, top, width, _ = ready['draft-cnav-quality']['rect']
            assert x + w < right and y == top and w == width
            x, y, w, h = ready['draft-scroll']['rect']
            pan = dict(t=1., type='scroll', x=x + w/2, y=y + h/2, dy=y + h/2 - ready['config-range-cn0']['rect'][1])
            edit_limit = [
                *choose, pan, dict(t=1.3, type='tap', key='config-range-cn0'),
                dict(t=1.5, type='key', name='a', cmd=True), dict(t=1.7, type='type', text='24')]
            case = 'draft-limit-error-' + band
            invalid_limit = render(case, library=seed, capture_at=2.5, events=edit_limit)
            assert not invalid_limit['start-analysis']['focusable'] and not invalid_limit['save-settings']['focusable']
            error = invalid_limit['draft-error']['text']
            assert '25–60 dB-Hz' in error
            assert ('测距载噪比' if band == 'l5' else 'Range C/N₀') in error
            visible_in(invalid_limit, 'draft-error', 'draft-footer')
            check_same_rects(ready, invalid_limit, band, ('draft-source', 'start-analysis'))
            if release < (0, 8, 9):
                assert invalid_limit['recording-check-error']['text'] == error
                continue
            assert 'recording-check-error' not in invalid_limit
            closed = render(case + '-closed', library=seed, capture_at=3,
                            events=[*edit_limit, dict(t=2, type='tap', key='nav-config')])
            assert not closed['launch-file']['focusable'] and closed['recording-check-error']['text'] == error
            visible_in(closed, 'recording-check-error', 'empty-analysis')
            # A retiring sidebar may still have inert elements during the transition.
            for name, owner in [(case, 'draft-error'), (case + '-closed', 'recording-check-error')]:
                nodes = [json.loads((path / (name + '.tree.json')).read_bytes())['accessibility']]
                announcements = []
                while nodes:
                    node = nodes.pop()
                    nodes.extend(node.get('children', []))
                    if node.get('role') == 'status' and node.get('name') == error:
                        announcements.append(node['key'])
                assert announcements == [owner], (name, announcements)
    valid = render('draft-long', events=[drop], capture_at=1.2, **options)
    assert valid['draft-source']['help'] == raw.name and valid['start-analysis']['focusable']
    assert valid['draft-filename']['text'] == raw.name and valid['draft-filename']['help'] == str(raw)
    assert not {'preview-demo', 'draft-prompt', 'choose-data', 'launch-file'} & valid.keys()
    visible_in(valid, 'draft-filename', 'empty-analysis')
    assert has_input_estimate(path, 'draft-long')
    blocked = render('commands-ignore-drop', 'commands', events=[dict(drop, t=.8)], capture_at=1.4, **options)
    assert blocked['command-query']['focused'] and blocked['timeline-panel']['inert']
    assert 'draft-filename' not in blocked
    invalid = render('draft-invalid', events=[drop, dict(t=1, type='tap', key='config-sample-rate'),
                     dict(t=1.2, type='key', name='a', cmd=True), dict(t=1.4, type='type', text='0')],
                     capture_at=2, **options)
    assert not invalid['start-analysis']['focusable'] and invalid['draft-error']['text']
    for key in ('draft-error', 'start-analysis'):
        visible_in(invalid, key, 'draft-footer')
    check_same_rects(valid, invalid, 'invalid sample rate', ('draft-source', 'start-analysis'))


def check_workspace(render, render_case, path, release):
    def tap(key):
        return dict(type='tap', key=key)

    def key(name, cmd=False):
        return dict(type='key', name=name, cmd=cmd)

    def capture(case, *steps, fresh=False, library='workspace-session', size='1568x900'):
        name = 'workspace-' + case
        events = [dict(step, t=0.25 + i * 0.65) for i, step in enumerate(steps)]
        run = render_case if fresh else render
        screen = run(name, library=library, size=size, events=events, capture_at=0.9 + len(steps) * 0.65)
        elements = json.loads((path / (name + '.tree.json')).read_bytes())['elements']
        return screen, elements

    def pane_element(elements, scope, name):
        matches = [e for e in elements if e.get('key') == name and scope in e['path'].split('/')[:-1]]
        assert len(matches) == 1, (scope, name, [e['path'] for e in matches])
        return matches[0]

    def table_viewport(elements):
        table = pane_element(elements, 'analysis-right', 'satellite-table')
        parent = table['path'].rsplit('/', 1)[0]
        matches = [e for e in elements if e['path'] == parent]
        assert len(matches) == 1, parent
        return table, matches[0]

    def shared_time(screen, elements, seconds):
        for name in ('timeline-panel', 'timeline-controls', 'timeline', 'time-ruler', 'cursor-time'):
            matches = [e for e in elements if e.get('key') == name]
            assert len(matches) == 1, (name, [e['path'] for e in matches])
            assert not {'analysis-left', 'analysis-right'} & set(matches[0]['path'].split('/')), name
        assert screen['cursor-time']['text'] == 'T + ' + seconds

    def wide(frame, seconds, prn, column='sat-sort-PRN', *, modal=False):
        screen, elements = frame
        shared_time(screen, elements, seconds)
        check_partitions(screen, 'workspace-wide', modal=modal)
        check_timeline(screen, 'workspace-wide', 0, 12_000)
        assert screen['inspector-prn']['text'] == prn and screen['inspector-time']['text'] == seconds
        left = pane_element(elements, 'analysis-dock', 'analysis-left')
        right = pane_element(elements, 'analysis-dock', 'analysis-right')
        lx, ly, lw, lh = left['rect']
        rx, ry, rw, rh = right['rect']
        ax, ay, aw, ah = screen['analysis-dock']['rect']
        assert 0 < lw and 0 < rw and abs(lw - rw) <= SEAM_TOLERANCE, (left, right)
        assert -0.1 <= rx - (lx + lw) <= SEAM_TOLERANCE, (left, right)
        assert abs(lx - ax) <= SEAM_TOLERANCE and abs(rx + rw - ax - aw) <= SEAM_TOLERANCE
        assert abs(ly - ry) <= SEAM_TOLERANCE and ly > ay
        assert abs(ly + lh - ay - ah) <= SEAM_TOLERANCE and abs(ry + rh - ay - ah) <= SEAM_TOLERANCE
        for side, page, content, satellite in (
                ('left', 'Tracking', 'tracking-single-canvas', 'G31'),
                ('right', 'Observations', None, 'G16')):
            scope = 'analysis-' + side
            pane = screen[scope]
            body = pane_element(elements, scope, page)
            visible_in({scope: pane, page: body}, page, scope)
            if content:
                item = pane_element(elements, scope, content)
                visible_in({page: body, content: item}, content, page)
            assert pane_element(elements, scope, 'activate-' + side + '-pane')['label'].endswith(satellite)
        assert pane_element(elements, 'analysis-left', 'tracking-single-prn-value')['text'] == 'G31'
        table, viewport = table_viewport(elements)
        panel = pane_element(elements, 'analysis-right', 'observations-panel')
        header = pane_element(elements, 'satellite-table', column)
        visible_in({'analysis-right': right, 'observations-panel': panel}, 'observations-panel', 'analysis-right')
        visible_in({'observations-panel': panel, 'viewport': viewport}, 'viewport', 'observations-panel')
        visible_in({'viewport': viewport, column: header}, column, 'viewport')
        assert table['rect'][2] > viewport['rect'][2], (table['rect'], viewport['rect'])
        return viewport

    split = key('\\', cmd=True)
    back, forward = key('[', cmd=True), key(']', cmd=True)
    setup = (tap('view-tracking'), tap('tracking-prn-g31'), tap('tracking-single-toggle'), split,
             tap('commands'), dict(type='type', text='G16 PLL', every=0.035), key('Enter'),
             tap('view-observations'), tap('next-epoch'))
    wide(capture('back', *setup, back, fresh=True, library='demo'), '4.000 s', 'G16')
    wide(capture('forward', *setup, back, forward, fresh=True, library='demo'), '4.100 s', 'G16')
    closed, elements = capture('shortcut-close', *setup, tap('activate-left-pane'), split,
                               fresh=True, library='demo')
    shared_time(closed, elements, '4.100 s')
    assert not {'analysis-left', 'analysis-right'} & closed.keys()
    assert closed['tracking-single-prn-value']['text'] == 'G31'

    copy_replay_fixture(path / 'demo.sqlite3', path / 'workspace-session.sqlite3')
    wide(capture('save', *setup), '4.100 s', 'G16')
    reopened = capture('reopen')
    viewport = wide(reopened, '4.100 s', 'G16')
    assert reopened[0]['run-status']['text'].startswith('Replay')
    x, y, width, height = viewport['rect']
    last_column = 'sat-sort-SEEN %'
    before_last = pane_element(reopened[1], 'satellite-table', last_column)
    assert before_last['rect'][0] >= x + width, before_last['rect']
    scrolled = capture('scroll-observations', dict(type='wheel', x=x + width / 2, y=y + height / 2, dx=-700, dy=0))
    assert wide(scrolled, '4.100 s', 'G16', column=last_column)['rect'] == viewport['rect']
    after_last = pane_element(scrolled[1], 'satellite-table', last_column)
    assert after_last['rect'][0] < before_last['rect'][0] and after_last['rect'][1:] == before_last['rect'][1:]
    if release >= (0, 8, 9):
        for (view, _), last in [(reopened, False), (scrolled, True)]:
            for suffix, enabled in [('prev', last), ('next', not last)]:
                button = view['right-satellite-table-' + suffix]
                assert button['focusable'] == enabled and button['inert'] != enabled, (suffix, last)
    check_same_rects(reopened[0], scrolled[0], 'workspace horizontal scroll',
                     ('tracking-single-canvas', 'inspector-panel', 'inspector-prn', 'inspector-time',
                      'timeline-panel', 'cursor-time'))
    for name in ('tracking-single-prn-value', 'tracking-single-time-value', 'tracking-single-cn0-value'):
        assert (pane_element(reopened[1], 'analysis-left', name)['text'] ==
                pane_element(scrolled[1], 'analysis-left', name)['text']), name
    wide(capture('activate-left', tap('activate-left-pane')), '4.100 s', 'G31')
    active_right = capture('activate-right', tap('activate-right-pane'))
    wide(active_right, '4.100 s', 'G16')

    secondary = dict(type='secondary-click', key='view-position')
    menu, elements = capture('context-menu', secondary)
    wide((menu, elements), '4.100 s', 'G16', modal=True)
    background = ('analysis-left', 'analysis-right', 'timeline-panel', 'timeline-scrub', 'timeline')
    partitions = (*background, 'resize-runs', 'resize-configuration', 'inspector-panel')
    assert all(menu[name]['inert'] for name in background), background
    check_same_rects(active_right[0], menu, 'workspace modal geometry', partitions)
    assert menu['workbench-context-menu']['role'] == 'menu' and not menu['workbench-context-menu']['inert']
    visible_in(menu, 'workbench-context-menu', 'workbench')
    for name in ('context-primary', 'context-other-pane'):
        item = pane_element(elements, 'workbench-context-menu', name)
        assert item['role'] == 'menuitem' and item['focusable'] and not item['inert'], (name, item)
        visible_in(menu, name, 'workbench-context-menu')
    dismissed = capture('context-dismiss', secondary, key('Escape'))
    wide(dismissed, '4.100 s', 'G16')
    assert 'workbench-context-menu' not in dismissed[0]
    assert all(not dismissed[0][name]['inert'] for name in background), background
    check_same_rects(active_right[0], dismissed[0], 'workspace dismissed geometry', partitions)

    for side, other, satellite, page in (('left', 'right', 'G31', 'Tracking'),
                                         ('right', 'left', 'G16', 'Observations')):
        screen, elements = capture('compact-' + side, tap('analysis-pane-switcher/activate-' + side + '-pane'),
                                   size='540x520')
        shared_time(screen, elements, '4.100 s')
        assert 'analysis-' + other not in screen
        scope = 'analysis-' + side
        body = pane_element(elements, scope, page)
        visible_in({scope: screen[scope], page: body}, page, scope)
        switcher = 'analysis-pane-switcher'
        active = 'activate-' + side + '-pane'
        assert pane_element(elements, switcher, active)['label'].endswith(satellite)
        visible_in(screen, switcher, 'analysis-dock')
        assert abs(screen[scope]['rect'][2] - screen['analysis-dock']['rect'][2]) <= SEAM_TOLERANCE
        for name in ('activate-left-pane', 'activate-right-pane'):
            assert sum(e.get('key') == name for e in elements) == 1, (side, name)
            selector = pane_element(elements, switcher, name)
            visible_in({**screen, name: selector}, name, switcher)
        close = 'close-' + side + '-pane'
        visible_in({**screen, close: pane_element(elements, switcher, close)}, close, switcher)

    closed, elements = capture('close-right', tap('close-right-pane'))
    shared_time(closed, elements, '4.100 s')
    assert not {'analysis-left', 'analysis-right', 'close-right-pane'} & closed.keys()
    assert closed['tracking-single-prn-value']['text'] == 'G31'
    assert closed['inspector-prn']['text'] == 'G31'


def check_palettes(render, prefs):
    expected = {
        ('graphite', 'dark'): ('#111214ff', '#1c1d21ff', '#313238ff'),
        ('graphite', 'light'): ('#f2f2f4ff', '#f8f8f9ff', '#dadbe0ff'),
        ('classic-blue', 'dark'): ('#0c121bff', '#202630ff', '#354150ff'),
        ('classic-blue', 'light'): ('#e6edf3ff', '#f7f8faff', '#cdd5dfff'),
    }
    library = 'palette-check'
    for (palette, scheme), (base, chrome, separator) in expected.items():
        name = f'{palette}-{scheme}'
        setting = prefs('palette-' + name, 'settings-appearance', 'palette-' + palette, 'scheme-' + scheme, library=library)
        assert setting['settings-window']['fill'] == base
        assert setting['settings-titlebar']['fill'] == chrome
        actual = render('main-' + name, library=library)
        assert actual['workbench']['fill'] == base
        assert actual['workbench-header']['fill'] == chrome
        assert actual['workbench-header']['borderColor'] == separator
        check_partitions(actual, name)
    default = prefs('palette-reset', 'settings-reset', library=library)
    assert default['settings-window']['fill'] == expected['graphite', 'dark'][0]
    assert render('palette-restored-main', library=library)['workbench']['fill'] == expected['graphite', 'dark'][0]


def copy_replay_fixture(source, destination):
    # Copy immutable runs and display settings into a new database. The app can then
    # save workspace state locally without changing the seed for the next scenario.
    with destination.open('xb'):
        pass
    seed_uri = source.as_uri() + '?mode=ro'
    # The seed process has exited. With no WAL left, SQLite can read the checkpointed
    # database directly without opening shared-memory sidecars for a read-only copy.
    wal = source.with_name(source.name + '-wal')
    if not wal.exists() or wal.stat().st_size == 0:
        seed_uri += '&immutable=1'
    with closing(sqlite3.connect(destination.as_uri(), uri=True)) as db, db:
        db.execute('ATTACH DATABASE ? AS seed', (seed_uri,))
        schemas = dict(db.execute("""SELECT name, sql FROM seed.sqlite_master
                                     WHERE type='table' AND name IN ('analysis_runs', 'workbench_preferences')"""))
        if 'analysis_runs' in schemas:
            db.execute(schemas['analysis_runs'])
            db.execute('INSERT INTO main.analysis_runs SELECT * FROM seed.analysis_runs')
        if 'workbench_preferences' in schemas:
            db.execute(schemas['workbench_preferences'])
            db.execute("""INSERT INTO main.workbench_preferences (name, value)
                          SELECT name, value FROM seed.workbench_preferences
                          WHERE name IN ('interface', 'layout', 'personal_layout')""")


def research_rows(library, query):
    uri = library.as_uri() + '?mode=ro'
    wal = library.with_name(library.name + '-wal')
    if not wal.exists() or wal.stat().st_size == 0:
        uri += '&immutable=1'
    with closing(sqlite3.connect(uri, uri=True)) as db:
        return db.execute(query).fetchall()


def replay_steps(db, steps):
    """Wait on mounted replay controls without moving the pointer or taking focus."""
    if not db.is_file() or not research_rows(db, "SELECT 1 FROM sqlite_master WHERE name='analysis_runs'"):
        return steps
    runs = dict(research_rows(db, "SELECT id, source FROM analysis_runs WHERE outcome='Complete'"))
    if not runs:
        return steps
    prefs = {}
    if research_rows(db, "SELECT 1 FROM sqlite_master WHERE name='workbench_preferences'"):
        prefs = dict(research_rows(db, "SELECT name,value FROM workbench_preferences WHERE name='interface'"))
    result = []
    if json.loads(prefs.get('interface', '{}')).get('restore_run', True):
        # The preview already has a timeline and example PRNs, but no saved annotations control.
        result.append(dict(t=.05, type='mark', name='reopened', key='timeline-annotations', wait_s=15))
    for event in steps:
        result.append(event)
        match = re.fullmatch(r'record-(\d+)', event.get('key', '')) if event.get('type') == 'tap' else None
        if match:
            source = json.loads(runs[int(match[1])])
            target = 'jump-LOSS' if source == 'Demo' else 'jump-TRK-START'
            result.append(dict(t=event['t'] + .15, type='mark', name=f"loaded-{len(result)}",
                               key=target, wait_s=15))
    return result


def check_run_actions(render, path, current_ui):
    """Drive the same menu on both sides of the compact layout breakpoint."""
    for width, height, lang, scheme in [(540, 520, 'zh-Hans', 'Light'), (1079, 760, 'English', 'Dark'),
                                        (1080, 760, 'zh-Hans', 'Dark'), (1081, 760, 'English', 'Light'),
                                        (1568, 900, 'English', 'Dark')]:
        library = f'run-actions-{width}'
        db = path / (library + '.sqlite3')
        copy_replay_fixture(path / 'demo.sqlite3', db)
        with closing(sqlite3.connect(db)) as c, c:
            # Fresh libraries use defaults until the user changes a setting.
            c.execute("INSERT OR REPLACE INTO workbench_preferences(name,value) VALUES('interface',?)",
                      (json.dumps(dict(language=lang, scheme=scheme)),))
            c.execute('''INSERT INTO analysis_runs
                         (id, source, outcome, started_at, samples, scans, detected, message, snapshot, settings)
                         SELECT 2, source, 'Failed', started_at+1000, samples,
                         scans, 0, 'test', NULL, settings FROM analysis_runs WHERE id=1''')
        query = 'SELECT id,settings,snapshot FROM analysis_runs ORDER BY id'
        original = research_rows(db, query)

        def show(name, *steps, **options):
            nav = ['nav-runs'] if width < COMPACT_WIDTH else []
            return render(library + '-' + name, *nav, *steps, size=f'{width}x{height}', library=library, **options)

        idle = show('idle')
        assert not {'archive-search', 'archive-favorites', 'archive-complete', 'project-new', 'recording-groups',
                    'runs-copy-settings', 'events-tab', 'latest-run', 'archive-file-size', 'record-snapshot-size-1'} & idle.keys()
        for control in ('archive-find', 'archive-filters'):
            visible_in(idle, control, 'runs-dock')
            assert idle[control]['rect'][2:] == [28, 28], (library, control)
            if current_ui:
                for prop in ('fill', 'borderColor', 'radius', 'shadows'):
                    assert idle[control][prop] == idle['open-settings'][prop], (library, control, prop)
        for key in ('new-analysis', 'archive-toggle', 'record-1', 'record-2', 'landmarks-toggle'):
            visible_in(idle, key, 'runs-dock')
            assert idle[key]['rect'][3] == 28, (library, key)
        for i in (1, 2):
            more = idle[f'run-more-{i}']
            assert more['rect'][2:] == [28, 28] and more['opacity'] == 0 and more['focusable']
            assert idle[f'record-name-{i}']['text'].endswith(f'#{i}'), 'Duplicate demo names need run IDs'
            assert idle[f'record-row-{i}']['radius'] == 6
        assert idle['record-row-1']['fill'] != idle['record-row-2']['fill']
        assert idle['record-name-1']['textStyle'] == idle['record-name-2']['textStyle']
        assert idle['record-1']['rect'][1] - idle['record-2']['rect'][1] == 31
        assert idle['record-status-2']['help'] == ('失败' if lang == 'zh-Hans' else 'Failed')
        assert idle['archive-count']['opacity'] == 0
        def check_dates(screen):
            for i in (1, 2):
                stamp = f'record-time-{i}'
                visible_in(screen, stamp, f'record-{i}')
                assert screen[stamp]['text'] == idle[stamp]['text']
                assert screen[stamp]['rect'] == idle[stamp]['rect']
                end = 0
                for part in ('record-name', 'run-starred', 'record-status', 'record-time', 'run-more'):
                    key = f'{part}-{i}'
                    if key in screen:
                        x, _, w, _ = screen[key]['rect']
                        assert end <= x and w > 0, (library, key, x, end)
                        end = x + w
            right = [sum(screen[f'record-time-{i}']['rect'][::2]) for i in (1, 2)]
            assert abs(right[0] - right[1]) < .5, (library, right)

        check_dates(idle)
        visible_in(idle, 'jump-REACQ', 'runs-scroll')
        assert ('快照' if lang == 'zh-Hans' else 'Snapshot') in idle['record-1']['help']
        assert ('库文件占用' if lang == 'zh-Hans' else 'Library files') in idle['archive-toggle']['help']
        assert ('⌘F' if MACOS else 'CtrlF') in ''.join(idle['archive-find']['help'].split())
        hover = show('hover', hover='record-2')
        visible_in(hover, 'run-more-2', 'runs-dock')
        selected = show('selected-hover', hover='record-1', dwell=.15)
        visible_in(selected, 'run-more-1', 'runs-scroll')
        check_dates(selected)
        check_dates(hover)
        collapsed = show('collapsed-events', 'landmarks-toggle')
        assert 'jump-REACQ' not in collapsed and 'jump-LOSS' not in collapsed
        history = show('collapsed-history', 'archive-toggle')
        assert 'record-1' not in history and 'jump-LOSS' in history
        visible_in(history, 'archive-count', 'runs-scroll')
        search = show('search', 'archive-find')
        assert search['archive-search']['focused'] and 'archive-find' not in search
        for screen in (hover, selected, search, collapsed):
            check_same_rects(idle, screen, library, ['runs-header', 'new-analysis', 'archive-filters', 'record-1',
                                                     'record-2', 'run-more-2', 'archive-count',
                                                     'record-name-1', 'record-name-2'])
        starred = show('starred', 'run-more-1', 'run-favorite-1')
        check_same_rects(idle, starred, library, ['record-1', 'record-name-1', 'run-more-1'])
        check_dates(starred)
        visible_in(starred, 'run-starred-1', 'record-1')
        marked = show('starred-failure', 'run-more-2', 'run-favorite-2')
        check_dates(marked)
        star = marked['run-starred-2']['rect']
        status = marked['record-status-2']['rect']
        assert star[0] + star[2] < status[0] and status[1] <= star[1] < status[1] + status[3], library
        assert status[0] + status[2] <= marked['run-more-2']['rect'][0], library
        filtered = show('filtered', 'archive-filters', 'archive-failed', 'archive-find', events=[
            dict(t=2.2, type='type', text='#1', every=.025)], capture_at=2.6)
        assert 'archive-empty' in filtered and 'project-reset-filters' in filtered
        assert not {'record-1', 'record-2'} & filtered.keys()
        closed = show('escape', 'archive-filters', 'archive-failed', 'archive-find', events=[
            dict(t=2.2, type='type', text='#1', every=.025), dict(t=2.5, type='key', name='Escape')], capture_at=2.9)
        assert closed['archive-find']['focused'] and 'archive-search' not in closed
        assert 'archive-clear-filters' in closed and 'record-2' in closed and 'record-1' not in closed
        filters = show('filters', 'archive-filters')
        assert filters['archive-all']['focused'] and filters['record-1']['inert']
        assert 'project-list' not in filters and 'project-clear' not in idle
        for key in ('run-actions', 'archive-all', 'archive-failed', 'archive-favorites', 'archive-group', 'project-new'):
            visible_in(filters, key, 'runs-dock')

        menu = show('menu', 'run-more-2')
        check_dates(menu)
        assert menu['record-2']['inert'] and menu['run-more-2']['help']
        for key in ['run-actions', 'run-favorite-2', 'run-edit-2', 'run-delete-2']:
            inside(menu[key], width, height, library)
            assert not menu[key]['inert'] and menu[key]['rect'][1] >= menu['workbench-header']['rect'][3]
        delete = ['run-more-2', 'run-delete-2']
        dialog = show('dialog', *delete)
        assert dialog['run-delete-cancel']['focused'] and dialog['record-2']['inert']
        background = ['runs-dock', 'current-run-1', 'signal-heading', 'workbench-header']
        if width >= COMPACT_WIDTH:
            background.extend(['analysis-dock', 'timeline', 'resize-runs', 'resize-configuration'])
        for screen in (menu, dialog):
            assert all(screen[key]['inert'] for key in background), (library, background)
        for key in ['run-delete-dialog', 'run-delete-confirm', 'run-delete-cancel']:
            inside(dialog[key], width, height, library)
        cancelled = show('cancel', *delete, 'run-delete-cancel')
        assert 'run-delete-dialog' not in cancelled and 'record-2' in cancelled
        assert all(not cancelled[key]['inert'] for key in background), library
        check_same_rects(menu, cancelled, library, [*background, 'record-2', 'run-more-2'])
        assert research_rows(db, query) == original
        removed = show('delete', *delete, 'run-delete-confirm')
        restored = show('restart')
        for screen in (removed, restored):
            assert 'record-2' not in screen and 'record-1' in screen and 'run-more-1' in screen
            assert 'run-edit-1' not in screen and 'run-favorite-1' not in screen
        assert research_rows(db, query) == original[:1]

    # No files are opened. The queue holds paths long enough to require truncation.
    library = 'runs-long-queue'
    db = path / (library + '.sqlite3')
    copy_replay_fixture(path / 'demo.sqlite3', db)
    # The replay fixture contains only runs and display preferences. Let the
    # workbench create the current project tables before populating the queue.
    render('runs-queue-initial', library=library)
    settings = json.loads(research_rows(db, 'SELECT settings FROM analysis_runs')[0][0])
    queue = [[{'File': dict(path=f'Ridge/l1ca-recording-north-approach-{i:02}.iq', format='Int8')}, settings]
             for i in range(12)]
    with closing(sqlite3.connect(db)) as c, c:
        c.executemany('INSERT INTO library_projects(name) VALUES(?)',
                      [(f'Ridge recording campaign, north approach, station {i}',) for i in range(12)])
        c.executemany('INSERT OR REPLACE INTO workbench_preferences(name,value) VALUES(?,?)',
                      [('pending', json.dumps(queue)), ('layout', json.dumps([True, True, False, 222, 262]))])
    rows = render('runs-queue-idle', library=library)
    hovered = render('runs-queue-hover', library=library, hover='queue-open-0')
    assert queue[0][0]['File']['path'] in hovered['queue-open-0']['help']
    assert rows['queue-more-0']['opacity'] == 0
    visible_in(hovered, 'queue-more-0', 'runs-dock')
    check_same_rects(rows, hovered, library, ['queue-open-0', 'queue-more-0', 'queue-open-1'])
    scroll = dict(t=.3, type='scroll', x=110, y=350, dy=-400)
    short = render('runs-queue-short', library=library, size='1080x520')
    scrolled = render('runs-queue-scrolled', library=library, size='1080x520', events=[scroll], capture_at=1.1)
    assert scrolled['queue-open-0']['rect'][1] < short['queue-open-0']['rect'][1]
    check_same_rects(short, scrolled, library, ['new-analysis', 'archive-find', 'archive-filters'])
    search = render('runs-queue-search', library=library, size='1080x520', events=[scroll,
                    dict(t=1.2, type='tap', key='archive-find')], capture_at=1.9)
    assert search['archive-search']['focused'] and search['record-1']['rect'][1] < search['queue-open-0']['rect'][1]
    visible_in(search, 'record-1', 'runs-scroll')
    for key in ('record-1', 'archive-search', 'archive-close-search', 'new-analysis'):
        visible_in(search, key, 'runs-dock')
    # A reveal that stops at the heading leaves its first match below a long queue.
    for action, steps in [('filter', ['archive-filters', 'archive-complete']),
                          ('project', ['archive-filters', 'project-select-none']),
                          ('reset', ['archive-find', 'archive-filters', 'archive-failed', 'project-reset-filters'])]:
        result = render('runs-queue-' + action, *steps, library=library, size='1080x520')
        visible_in(result, 'archive-toggle', 'runs-scroll')
        visible_in(result, 'record-1', 'runs-scroll')
        check_same_rects(short, result, library, ['new-analysis', 'archive-find', 'archive-filters'])
        assert ('project-clear' in result) == (action == 'project')
    editor = render('runs-queue-editor', 'archive-filters', 'project-new', library=library, size='1080x520')
    assert editor['config-project-name']['focused']
    for key in ('config-project-name', 'project-save', 'project-cancel'):
        visible_in(editor, key, 'runs-scroll')
    for name, steps, expected in [('shown', [], 'copy-config'), ('hidden', ['nav-config'], 'edit-copy')]:
        selected = render('runs-queue-' + name, 'queue-open-0', *steps, library=library)
        assert {'runs-copy-settings', 'edit-copy', 'copy-config'} & selected.keys() == {expected}
    menu = render('runs-queue-last', library=library, events=[
        dict(t=.3, type='scroll', x=110, y=350, dy=-400), dict(t=1.2, type='tap', key='queue-more-11')],
        capture_at=1.9)
    assert not menu['queue-down-11']['focusable'] and menu['queue-up-11']['focused']
    for key in ('run-actions', 'queue-up-11', 'queue-down-11', 'queue-remove-11'):
        visible_in(menu, key, 'runs-dock')
    assert 'run-delete-1' not in menu and menu['queue-open-11']['inert']
    assert json.loads(research_rows(db, "SELECT value FROM workbench_preferences WHERE name='pending'")[0][0]) == queue


def prepare_research_fixture(path, library):
    copy_replay_fixture(path / 'demo.sqlite3', library)
    baseline_query = 'SELECT id, settings, snapshot FROM analysis_runs ORDER BY id'
    demo, = research_rows(library, baseline_query)
    ref, = research_rows(path / 'reference.sqlite3', '''SELECT source, settings, outcome, started_at,
                                                        samples, scans, detected, message, snapshot FROM analysis_runs''')
    with closing(sqlite3.connect(library)) as db, db:
        reference_id = db.execute('''INSERT INTO analysis_runs
            (source, settings, outcome, started_at, samples, scans, detected, message, snapshot)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)''', ref).lastrowid
    baseline = [demo, (reference_id, ref[1], ref[-1])]
    assert research_rows(library, baseline_query) == baseline
    return baseline_query, baseline


def check_research(render, path):
    def tap(key):
        return dict(type='tap', key=key)

    def text(value):
        return dict(type='type', text=value, every=0.03)

    def panel(query):
        return (tap('commands'), text(query), dict(type='key', name='Enter'))

    def show(case, *steps):
        events = [dict(step, t=0.25 + 0.85 * i) for i, step in enumerate(steps)]
        frame = render('research-' + case, library=library, events=events, capture_at=0.9 + 0.85 * len(steps))
        assert 'research-status' not in frame, frame.get('research-status')
        return frame

    # All stages deliberately reuse this copy. render_case would start a fresh
    # workspace and would omit the annotations and presets being tested here.
    library = 'research-session'
    db = path / (library + '.sqlite3')
    baseline_query, baseline = prepare_research_fixture(path, db)
    (demo_id, settings, saved), (reference_id, _, _) = baseline
    demo, reference = tap(f'record-{demo_id}'), tap(f'record-{reference_id}')
    notes, presets = panel('Annotations'), panel('Workspace presets')
    editor = (tap('research-add'), tap('research-input'))
    note = 'G16 baseline at 4.1 s'
    added = show('annotation-save', demo, tap('view-tracking'), tap('tracking-prn-g16'), tap('next-epoch'),
                 *notes, *editor, text(note), tap('commands'), dict(type='key', name='Escape'),
                 tap('research-save'))
    run = json.loads(saved)
    times = snapshot_times(run, settings)
    note_index = times.index(4_100)
    sample = run['epochs'][note_index]['start_sample']
    note_query = 'SELECT id, run_id, epoch, sample, prn, text FROM run_annotations'
    saved_note, = research_rows(db, note_query)
    note_id = saved_note[0]
    assert saved_note[1:] == (demo_id, note_index, sample, 16, note)
    note_key = f'annotation-jump-{note_id}'
    assert added[note_key]['label'] == note
    visible_in(added, note_key, 'research-scroll')

    reopened = show('annotation-reopen', tap('next-epoch'), *notes)
    assert reopened['cursor-time']['text'] == 'T + 4.200 s'
    assert reopened[note_key]['label'] == note
    visible_in(reopened, note_key, 'research-scroll')
    jumped = show('annotation-jump', *notes, tap(note_key))
    assert jumped['inspector-run-id']['text'] == f'#{demo_id}'
    assert jumped['cursor-time']['text'] == 'T + 4.100 s' and jumped['inspector-prn']['text'] == 'G16'
    assert 'research-panel' not in jumped
    other = show('annotation-other-record', reference, *notes)
    assert other['inspector-run-id']['text'] == f'#{reference_id}'
    assert 'research-panel' in other and not any(key.startswith('annotation-jump-') for key in other)
    returned = show('annotation-original-record', demo, *notes)
    assert returned['inspector-run-id']['text'] == f'#{demo_id}' and returned[note_key]['label'] == note
    visible_in(returned, note_key, 'research-scroll')

    loss_index = times.index(5_200)
    diagnose = loss_review_key(run, loss_index, 16)
    event = 'event-' + diagnose.removeprefix('diagnose-loss-')
    selected = show('preset-source-event', tap('jump-LOSS'), tap('events'))
    assert selected['cursor-time']['text'] == 'T + 5.200 s'
    visible_in(selected, 'jump-seconds', 'event-list')
    for key in (event, diagnose):
        visible_in(selected, key, 'event-rows')
    preset_name = 'G16 tracking review'
    added_preset = show('preset-save', tap(diagnose), *presets, *editor, text(preset_name), tap('research-save'),
                        tap('research-close'))
    assert added_preset['loss-review-message']['text'] == 'LOSS G16'
    assert added_preset['loss-review-classification']['text'] == 'Confirmed loss of lock'
    assert added_preset['cursor-time']['text'] == 'T + 5.200 s'
    (preset_id, name, raw), = research_rows(db, 'SELECT id, name, layout FROM workspace_presets')
    assert name == preset_name
    layout = json.loads(raw)
    assert not {'cursor', 'run_id', 'events'} & layout.keys(), layout
    assert layout['left']['prn'] == 16 and layout['left']['single_tracking'], layout
    assert layout['left'].get('loss') is None and layout['right'] is None, layout

    reopened_preset = show('preset-reopen')
    assert reopened_preset['loss-review-message']['text'] == 'LOSS G16'
    assert reopened_preset['loss-review-classification']['text'] == 'Confirmed loss of lock'
    assert reopened_preset['cursor-time']['text'] == 'T + 5.200 s'
    apply = f'preset-apply-{preset_id}'
    ready = show('preset-list', tap('view-overview'), tap('jump-REACQ'), *presets)
    assert ready['cursor-time']['text'] == 'T + 6.400 s' and ready[apply]['label'] == preset_name
    visible_in(ready, apply, 'research-scroll')
    applied = show('preset-apply', *presets, tap(apply))
    assert applied['cursor-time']['text'] == 'T + 6.400 s'
    assert applied['tracking-single-prn-value']['text'] == 'G16'
    assert not {'loss-review', 'research-panel'} & applied.keys()

    other_ready = show('preset-other-record', reference, tap('last-epoch'), *presets)
    assert other_ready['inspector-run-id']['text'] == f'#{reference_id}'
    visible_in(other_ready, apply, 'research-scroll')
    reused = show('preset-reuse', *presets, tap(apply))
    assert reused['inspector-run-id']['text'] == f'#{reference_id}'
    assert reused['cursor-time']['text'] == other_ready['cursor-time']['text']
    assert reused['tracking-single-prn-value']['text'] == 'G16'
    assert not {'loss-review', 'research-panel'} & reused.keys()
    assert research_rows(db, note_query) == [saved_note]
    assert research_rows(db, baseline_query) == baseline


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=BINARY)
    parser.add_argument('--u2-only', action='store_true', help='Run the saved-example event comparison checks only')
    parser.add_argument('--output-dir', type=Path, help='Keep artifacts in a new or empty directory, even on failure')
    parser.add_argument('--event-replay-library', type=Path,
                        help='Check LOSS evidence and replay for the complete LabSat L1 recording in this read-only library')
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f'Expected an executable GNSScope binary: {binary}')
    if args.output_dir is None:
        target = ROOT / 'target'
        target.mkdir(exist_ok=True)
        artifacts = tempfile.TemporaryDirectory(dir=target, prefix='rune-check-')
    else:
        try:
            output = fresh_directory(args.output_dir, allow_empty=True)
        except (OSError, ValueError) as error:
            parser.error(f'cannot use --output-dir: {error}')
        print(f'Keeping native check artifacts in {output}', flush=True)
        artifacts = nullcontext(output)

    with artifacts as scratch:
        path = Path(scratch)
        recording = None
        if args.event_replay_library is not None:
            seed = args.event_replay_library.resolve(strict=True)
            checkpointed(seed)
            copy = path / 'event-source.sqlite3'
            with seed.open('rb') as src, copy.open('xb') as dest:
                shutil.copyfileobj(src, dest)
            recording = load_event_recording(copy)
        count = 0

        def render(name, *taps, size='1568x900', library=None, settings=False, launch_at=None,
                   escape=False, scale=1, first_tap=0.25, hover=None, dwell=0.45, leave=False,
                   keyboard_focus=False, focus_help=None, events=(), capture_at=None):
            nonlocal count
            script = path / (name + '.json')
            steps = [dict(t=first_tap + i * 0.55, type='tap', key=k) for i, k in enumerate(taps)]
            if escape:
                steps.append(dict(t=0.32, type='key', name='Escape'))
            at = launch_at if launch_at is not None else 0.9 + len(taps) * 0.55
            if keyboard_focus:
                steps.append(dict(t=0.3, type='key', name='Tab'))
                at = 0.4
            if hover:
                # Start on a known frame. Never fast-forward through the delay with --settle.
                entered = 0.3 + len(taps) * 0.55
                steps.append(dict(t=entered, type='move', key=hover))
                at = entered + dwell
                if leave:
                    steps.append(dict(t=at - 0.05, type='move', key='workbench-logo'))
            if capture_at is not None:
                at = capture_at
            steps.extend(events)
            db = path / ((library or name) + '.sqlite3')
            if not settings:
                steps = replay_steps(db, steps)
                if 'reference-iq' in taps or 'demo-observations' in taps:
                    steps.append(dict(t=first_tap + .45, type='mark', name='saved', key='record-1', wait_s=25))
            with script.open('x', encoding='utf-8') as file:
                json.dump(steps, file)
            tree = path / (name + '.tree.json')
            snapshot = path / (name + '.png')
            env = dict(os.environ, GNSSCOPE_RUNE_LIBRARY=str(db),
                       GNSSCOPE_SPLASH='1' if launch_at is not None else '0')
            command = [str(binary), '--size', size, '--scale', str(scale),
                       '--at', str(at), '--script', str(script),
                       '--tree', str(tree), '--snap', str(snapshot)]
            if not (hover or keyboard_focus or events or 'reference-iq' in taps):
                command.append('--settle')
            if settings:
                command.extend(['--window', 'settings'])
            if MACOS:
                command.append('--chrome')
            run = subprocess.run(command, check=True, env=env, timeout=40, stderr=subprocess.PIPE, encoding='utf-8')
            if MACOS:
                assert ', 0 overlapping elements' in run.stderr, (name, run.stderr)
            data = json.loads(tree.read_bytes())
            assert not data['warnings'], (name, data['warnings'])
            for element in data['elements']:
                assert element.get('key') not in ('open-recording', 'open-compact'), name
                if 'workbench-header/' in element.get('path', ''):
                    assert not element.get('text', '').startswith('Open IQ'), name
            keys = {e['key']: e for e in data['elements'] if e.get('key')}
            if settings:
                assert 'settings-window' in keys and 'workbench' not in keys
                w, h = keys['settings-window']['rect'][2:]
                sections = dict(general=('language-en', 'language-zh', 'pref-restore', 'pref-launch', 'pref-events'),
                                appearance=('scheme-system', 'scheme-light', 'scheme-dark', 'accent-teal', 'accent-rose',
                                            'palette-graphite', 'palette-classic-blue'),
                                updates=('pref-auto-update', 'update-status', 'update-check',
                                         'route-github', 'route-gh-proxy'),
                                about=('about-icon', 'about-name', 'about-purpose', 'about-version', 'about-copy',
                                       'about-author', 'about-repository', 'about-notes', 'about-updates'))
                active, = (s for s in sections if f'settings-{s}-page' in keys)
                controls = ('settings-title', 'settings-heading', 'settings-reset', *(f'settings-{s}' for s in sections))
                for section in sections:
                    tab = keys['settings-' + section]
                    assert tab['role'] == 'tab' and tab['focusable'], name
                    selected = choice_surface(keys, tab['key'])['fill'] != '#00000000'
                    assert selected == (section == active), (name, section)
                for control in sections[active]:
                    visible_in(keys, control, active + '-scroll')
                if active == 'about':
                    assert keys['settings-heading']['role'] == 'heading'
                    assert keys['about-name']['text'] == 'GNSScope'
                    assert not any(e.get('text') in ('About GNSScope', '关于 GNSScope') for e in data['elements'])
                    visible_in(keys, 'about-sky', 'settings-window')
                    sky_x, _, sky_w, sky_h = keys['about-sky']['rect']
                    assert abs(sky_w - 2.5 * sky_h) < TOLERANCE and abs(sky_x + sky_w - w) < TOLERANCE, name
                    assert sky_x >= keys['about-scroll']['rect'][0] - TOLERANCE, name
                    # Keep the heading left of the solar arrays, starting at 62% of the artwork.
                    for key in ('about-icon', 'about-name', 'about-purpose'):
                        visible_in(keys, key, 'settings-heading')
                        x, _, width, _ = keys[key]['rect']
                        assert x + width <= sky_x + 0.62 * sky_w, (name, key)
                    assert keys['about-author-name']['text'] == 'Wenhao Li'
                    assert keys['about-handle']['text'] == '@Sereinme'
                    assert keys['about-repository-name']['text'] == 'Sereinme/GNSScope'
                    assert keys['about-author-title']['text'] in ('Author', '作者')
                    assert 'GPS' in keys['about-purpose']['text']
                    visible_in(keys, 'about-handle', 'about-author')
                    requested = []
                    for key, url in [('about-author', 'https://github.com/Sereinme'),
                                     ('about-repository', 'https://github.com/Sereinme/GNSScope')]:
                        assert keys[key]['focusable'] and keys[key]['role'] == 'link'
                        assert keys[key]['help'] == url
                        visible_in(keys, key + '-icon', key)
                        x, _, width, height = keys[key + '-icon']['rect']
                        assert width == height and width >= 28 and x + width < keys[key + '-name']['rect'][0], name
                        visible_in(keys, key + '-name', key)
                        visible_in(keys, key + '-title', key)
                        if key in taps:
                            requested.append(url)
                    assert re.findall(r'rune: open_url (\S+)', run.stderr) == requested
                for key in controls:
                    inside(keys[key], w, h, name)
                if MACOS:
                    assert keys['settings-title']['rect'][1] >= keys['settings-titlebar']['rect'][3]
            else:
                root = keys['workbench']['rect']
                viewport = [0, 0, *data['viewport']]
                assert all(abs(a - b) <= SEAM_TOLERANCE for a, b in zip(root, viewport)), (name, root, viewport)
                check_titlebar(data['elements'], name)
                check_icon_controls(data['elements'], name)
            assert snapshot.stat().st_size > 10000, name
            count += 1
            if events and 'timeline-preview-time' in keys:
                preview = keys['timeline-preview-time']
                if preview['opacity'] > 0:
                    assert data['pointer']['cursor'] == 'ew-resize', name
                    x, y, w, h = keys['timeline']['rect']
                    left, top, width, height = keys['timeline-preview']['rect']
                    assert x <= left and left + width <= x + w, name
                    assert y <= top and top + height <= y + h, name
            if keyboard_focus or focus_help:
                focused = [e for e in keys.values() if e['focused'] and e['focusVisible']]
                assert len(focused) == 1 and focused[0].get('help'), name
                if focus_help:
                    assert focused[0]['key'] == focus_help, (name, focused[0]['key'])
                assert data.get('tooltip', {}).get('text') == focused[0]['help'], name
            if hover:
                tip = data.get('tooltip')
                if leave or dwell < 0.35:
                    assert not tip, (name, tip)
                else:
                    assert tip and tip['text'] == keys[hover]['help'], (name, tip, keys[hover].get('help'))
                    inside(dict(tip, key=hover), *keys['workbench']['rect'][2:], name)
            return keys

        def render_case(name, *taps, library, **options):
            copy_replay_fixture(path / (library + '.sqlite3'), path / (name + '.sqlite3'))
            return render(name, *taps, **options)

        if args.u2_only:
            render('demo', 'demo-observations')
            check_event_comparison(render_case, path)
            print(f'{count} native U2 rendering checks passed')
            return

        for size in ('540x520', '800x720', '1000x760', '1079x760', '1080x760', '1081x760', '1100x800', '1280x800', '1440x900', '1568x900', '1728x1117'):
            screen = render('overview-' + size, size=size)
            assert screen['pvt-utc']['text'] == '2026-11-30 23:59:46.000' and not screen['pvt-utc'].get('textCut'), size
            assert 'sat-sort-STATE' not in screen and screen['sat-sort-PRN']['help'].endswith('Ascending')
            assert 'simulated-notice' not in screen and 'G16' in screen['source-type']['description']
            assert {'sky-canvas', 'enu-canvas', 'cn0-panel', 'satellite-table', 'timeline'} <= screen.keys(), size
            assert screen['cn0-read-g16']['text'] == '36.2'
            if screen['analysis-dock']['rect'][2] < 769:
                assert 'overview-metrics' in screen and screen['cn0-detail']['text'] == 'dB-Hz', size
                visible_in(screen, 'overview-metrics', 'Overview')
                visible_in(screen, 'sky-canvas', 'Overview')
            else:
                assert 'overview-metrics' not in screen and screen['cn0-detail']['text'] == 'Mean 40.4 dB-Hz', size
            assert screen['cursor-time']['text'] == 'T + 4.000 s'
            assert screen['view-overview']['rect'][1] == screen['view-compare']['rect'][1], size
            check_timeline(screen, size, 0, 12_000)
            check_partitions(screen, size)
            if size == '1568x900':
                check_icon_motion(render, screen)
                check_sidebar_drags(render, screen)
                visible_in(screen, 'sat-g19', 'Overview')
        for size in ('540x520', '1080x760', '1081x760', '1568x900'):
            rows = render('observations-sort-' + size, 'view-observations', 'sat-sort-PRN', size=size)
            assert rows['sat-sort-PRN']['help'].endswith('Descending')
            assert rows['sat-g31']['rect'][1] < rows['sat-g03']['rect'][1]
            assert rows['cursor-time']['text'] == 'T + 4.000 s'
            left, _, width, _ = rows['observations-panel']['rect']
            x, _, w, _ = rows['sat-sort-PVT']['rect']
            assert x + w <= left + width - 12 + TOLERANCE, (size, x, w, left, width)
        enter_focus = ('commands', 'command-focus')
        for size in ('540x520', '1080x760', '1568x960'):
            focus = render('focus-' + size, 'view-tracking', 'tracking-prn-g16', *enter_focus,
                           size=size, hover='focus-layout')
            assert not {'runs-dock', 'configuration-dock'} & focus.keys()
            assert {'tracking-history-panel', 'time-ruler', 'tracking-prn-g16'} <= focus.keys()
            assert focus['cursor-time']['text'] == 'T + 4.000 s'
            assert 'Exit' in focus['focus-layout']['help']
            assert focus['analysis-dock']['rect'][2] >= int(size.split('x')[0]) - 32
            assert focus['tracking-history-unit']['text'] == 'dB-Hz'
            assert focus['tracking-lock-summary']['text'] == '8 locked'
            assert focus['tracking-selected-value']['text'] == '36.2'
            plot = focus['tracking-history']['rect']
            inside(focus['tracking-history'], *focus['workbench']['rect'][2:], size)
            if size == '540x520':
                _, scroll_y, _, scroll_h = focus['Tracking']['rect']
                _, tick_y, _, tick_h = focus['tracking-history-tick-0']['rect']
                assert plot[3] == 174 and tick_y + tick_h <= scroll_y + scroll_h + TOLERANCE, (size, plot)
                plain = render('tracking-unselected-min', 'view-tracking', *enter_focus, size=size)
                assert 'tracking-selected-status' not in plain
                assert plain['tracking-history']['rect'] == plot
                missing = render('tracking-missing-min', 'ruler-6000', 'view-tracking',
                                 'tracking-prn-g16', *enter_focus, size=size)
                assert missing['tracking-selected-value']['text'] == '—'
                assert missing['tracking-lock-summary']['text'] == '7 locked'
                assert missing['tracking-history']['rect'] == plot
        check_acquisition(render, path)
        check_single_satellite(render)
        original = render('uneven-layout', 'nav-runs')
        restored = render('restore-layout', 'nav-runs', *enter_focus, 'focus-layout')
        assert 'runs-dock' not in restored
        for pane in ('configuration-dock', 'analysis-dock'):
            assert original[pane]['rect'] == restored[pane]['rect']
        tracking = ('view-tracking', 'tracking-prn-g16', *enter_focus)
        # Schedule the next event relative to the final tap, including the palette entry.
        focused_at = .25 + .55 * (len(tracking) - 1)
        probe = render('chart-probe', *tracking,
                       events=[dict(t=focused_at + .55, type='move', key='tracking-history')])
        readout = probe['tracking-history-hover-readout']
        assert 'G16' in readout['text'] and 'dB-Hz' in readout['text']
        assert readout['rect'][2] >= 190 and probe['cursor-time']['text'] == 'T + 4.000 s'
        expand = dict(t=focused_at + .35, type='double-click', key='tracking-history')
        large = render('chart-large', *tracking, events=[expand])
        assert 'diagnostic-chart-expanded' in large
        assert large['tracking-history']['rect'][3] > probe['tracking-history']['rect'][3]
        assert large['cursor-time']['text'] == probe['cursor-time']['text']
        back = render('chart-return', *tracking, events=[expand, dict(t=focused_at + .88, type='key', name='Escape')])
        assert 'diagnostic-chart-expanded' not in back
        assert back['cursor-time']['text'] == probe['cursor-time']['text']
        assert back['tracking-history']['rect'] == probe['tracking-history']['rect']
        armed = render('chart-marker-armed', *tracking, 'tracking-history-mark-b', size='540x520')
        assert armed['tracking-history-mark-b']['borderColor'] != armed['tracking-history-mark-a']['borderColor']
        assert armed['tracking-history-tool']['text'] == 'Click a snapshot for cursor B'
        assert 'tracking-history-measurements' not in armed
        assert not {'tracking-history-reset', 'tracking-history-clear-markers'} & armed.keys()
        for size in ('540x520', '1080x760', '1568x900'):
            select, trace = 'tracking-prn-g16', 'tracking-history-legend-g16'
            initial = render('legend-initial-' + size, 'view-tracking', size=size)
            hidden = render('legend-hidden-' + size, 'view-tracking', trace, select, size=size)
            assert initial[trace]['label'] == 'Hide trace G16' and hidden[trace]['label'] == 'Show trace G16'
            assert hidden['tracking-selected-value']['text'] == '36.2' and hidden['cursor-time']['text'] == 'T + 4.000 s'
            assert '36.2 dB-Hz' in hidden[select]['help']
            assert ('tracking-prn-value-g16' in hidden) == (size == '1568x900')
            for key in (trace, select):
                assert hidden[key]['focusable']
                visible_in(hidden, key, 'Tracking')
            x, y, w, _ = hidden[trace]['rect']
            assert hidden[select]['rect'][:2] == [x + w, y]
            check_same_rects(initial, hidden, 'legend-' + size, (select, trace, 'tracking-history', 'tracking-table'))

        # Follow the example in the replay guide. Isolating a trace keeps the
        # selection and measuring across the gap counts only locked snapshots.
        left, top, width, height = probe['tracking-history']['rect']
        def endpoint(offset, seconds):
            return dict(t=focused_at + offset, type='tap', y=top + height / 2,
                        x=left + 7 + (width - 14) * seconds / 12)
        isolated = render('legend-outage', *tracking, events=[
            dict(t=focused_at + .55, type='double-click', key='tracking-history-legend-g16'),
            dict(t=focused_at + 1.1, type='tap', key='tracking-history-mark-a'), endpoint(1.65, 5.1),
            dict(t=focused_at + 2.2, type='tap', key='tracking-history-mark-b'), endpoint(2.75, 6.4),
        ], capture_at=focused_at + 3.2)
        assert isolated['cursor-time']['text'] == 'T + 4.000 s'
        assert isolated['tracking-history-legend-g16']['label'] == 'Hide trace G16'
        assert isolated['tracking-history-legend-g31']['label'] == 'Show trace G31'
        assert isolated['tracking-selected-value']['text'] == '36.2'
        for key, expected in [('measure-a', '5.1 s'), ('measure-b', '6.4 s'),
                              ('delta-time', '1.3 s'), ('interval-count', '2')]:
            assert isolated['tracking-history-' + key]['text'] == expected, key

        def mark_interval(last):
            armed_at = focused_at + 2 * .55
            return [dict(t=armed_at + .30, type='key', name='Enter'),
                    dict(t=armed_at + .55, type='tap', key='tracking-history-mark-b'),
                    dict(t=armed_at + .82, **last)]

        for size in ('540x520', '1080x760', '1380x970'):
            measured = render('chart-measure-' + size, *tracking, 'tracking-history-expand',
                              'tracking-history-mark-a', size=size,
                              events=mark_interval(dict(type='key', name='Enter')))
            _, top, _, height = measured['expanded-chart-scroll']['rect']
            for part in ('zoom-tools', 'marker-tools', 'measure-endpoints', 'measure-deltas',
                         'measure-stats', 'measure-a', 'measure-b', 'interval-stats', 'interval-count'):
                item = measured['tracking-history-' + part]
                assert 'diagnostic-chart-expanded' in item['path']
                x, y, w, h = item['rect']
                assert x >= 0 and x + w <= int(size.split('x')[0]), (size, part, item['rect'])
                assert top <= y and y + h <= top + height + TOLERANCE, (size, part, item['rect'])
            mark_a, mark_b = (measured['tracking-history-mark-' + mark] for mark in ('a', 'b'))
            assert mark_a['fill'] != mark_b['fill'] and all(m['fill'] != '#00000000' for m in (mark_a, mark_b))
            assert measured['tracking-history-delta-time']['text'] == '0 s'
            assert measured['tracking-history-interval-count']['text'] == '1'
            assert 'tracking-history-clear-markers' in measured
        # In the 12 s example, ruler-6000 is centered on a printed tick at both widths.
        for size, scale in [('540x520', 1), ('1568x960', 2)]:
            def scrub(case, *events):
                return render('scrub-' + case + '-' + size, size=size, scale=scale, events=events)

            over = dict(t=0.85, type='move', key='ruler-6000')
            for key in ('timeline', 'time-ruler', 'ruler-6000'):
                hovered = scrub(key, dict(over, key=key))
                assert hovered['timeline-preview-time']['text'] == '6.000 s'
                assert hovered['timeline-preview-time']['opacity'] > 0.99
                assert hovered['cursor-time']['text'] == 'T + 4.000 s'
            gone = scrub('leave', dict(over, t=0.3), dict(t=0.7, type='move', key='workbench-logo'))
            assert gone['timeline-preview-time']['opacity'] == 0
            assert not gone['timeline-preview-time'].get('text')
            clicked = scrub('click', dict(t=0.3, type='tap', key='ruler-6000'))
            assert clicked['cursor-time']['text'] == 'T + 6.000 s'
            x, _, width, _ = hovered['timeline']['rect']
            y = hovered['time-ruler']['rect'][1] + 7
            drag = [dict(t=t, type=kind, x=x + 7 + f * (width - 14), y=y)
                    for t, kind, f in [(0.5, 'down', 0.25), (0.65, 'move', 0.75), (0.75, 'up', 0.75)]]
            assert scrub('drag', *drag)['cursor-time']['text'] == 'T + 9.000 s'
            zoom = dict(t=0.2, type='tap', key='zoom-in')
            assert scrub('zoom-drag', zoom, *drag)['cursor-time']['text'] == 'T + 5.500 s'
            reset = scrub('reset', zoom, dict(t=0.55, type='double-click', key='time-ruler'))
            assert reset['zoom-level']['text'] == '1×'
        render('tab-help', keyboard_focus=True)
        render('brief-hover', 'view-observations', hover='export', dwell=20 / 60)
        tools = render('export-tooltip', 'view-observations', hover='export', dwell=21 / 60)
        render('leave-export', 'view-observations', hover='export', leave=True)
        render('narrow-tip', size='540x520', hover='open-settings')
        render('zoom-tip', hover='zoom-in', scale=2)
        render('play-tip', hover='play')
        paused = render('playing-tip', 'play', hover='play')
        assert 'Pause' in paused['play']['help'] and 'Space' in paused['play']['help']
        collapsed = render('collapsed-tip', 'nav-runs', hover='nav-runs')
        assert 'Show' in collapsed['nav-runs']['help'] and 'runs-dock' not in collapsed
        measured = render('marker-tip', 'reference-time', 'next-epoch', hover='reference-time')
        assert 'Clear' in measured['reference-time']['help']
        assert measured['reference-delta']['text'] == 'Δt +0.100 s'
        narrow = render('compact-marker', 'reference-time', 'next-epoch', 'zoom-in', size='540x520')
        assert narrow['reference-delta']['text'] == 'Δt +0.100 s'
        assert narrow['timeline-controls']['rect'][3] <= 30
        assert narrow['zoom-level']['text'] == '2×'
        modifier = '⌘' if MACOS else 'Ctrl'
        for key, shortcut in [('nav-runs', 'B'), ('export', 'E'), ('commands', 'K'),
                              ('nav-config', 'I'), ('open-settings', ','), ('new-analysis', 'N')]:
            tip = ''.join(tools[key]['help'].split())
            assert modifier + shortcut in tip, (key, tip)
        assert 'Export' in tools['export']['help'] and 'CSV' in tools['export']['help']
        assert {'source-type', 'signal-heading', 'metric', 'play-rate', 'zoom-level'} <= tools.keys()
        demo_tip = render('example-help', hover='source-type')['source-type']['help']
        assert all(value in demo_tip for value in ('G16', '5.2', '6.4'))
        for page, key in [('iq', 'spectrum-panel'), ('acquisition', 'acquisition-log'),
                          ('tracking', 'tracking-history-panel'), ('navigation', 'navigation-table'),
                          ('observations', 'observations-panel'), ('position', 'position-series'),
                          ('compare', 'compare-table-panel')]:
            screen = render(page, 'view-' + page)
            assert key in screen and screen['cursor-time']['text'] == 'T + 4.000 s', page
            assert 'simulated-notice' not in screen and 'position-pin-1' not in screen
        pinned = render('position-pinned', 'view-position', 'position-pin-0')
        assert pinned['position-pin-1']['focusable']
        cleared = render('position-cleared', 'view-position', 'position-pin-0', 'position-pin-1')
        assert 'position-pin-1' not in cleared and cleared['position-pin-0']['focused']
        assert cleared['cursor-time']['text'] == 'T + 4.000 s'
        export = render('spectrum-formats', 'view-iq', 'spectrum-export')
        for fmt in ('svg', 'pdf', 'png', 'csv', 'json'):
            control = export['paper-' + fmt]
            assert control['rect'][3] == 28 and control['focusable'] and control['help']
        back = render('spectrum-escape', 'view-iq', 'spectrum-export',
                      events=[dict(t=1.4, type='key', name='Escape')])
        assert back['spectrum-export']['focused'] and 'paper-svg' not in back
        assert back['cursor-time']['text'] == 'T + 4.000 s'
        screen = render('pinned', 'view-compare', 'pin-baseline')
        assert 'unpin-baseline' in screen
        assert 'unpin-baseline' not in render('cleared', 'view-compare', 'pin-baseline', 'unpin-baseline')
        lost = render('lost', 'jump-LOSS', *(['next-epoch'] * 5))
        assert lost['jump-LOSS']['label'] == 'Confirmed loss of lock · G16 · 5.200 s'
        assert lost['jump-REACQ']['label'] == 'Lock restored · G16 · 6.400 s'
        assert lost['cursor-time']['text'] == 'T + 5.700 s'
        assert lost['cn0-read-g16']['text'] == 'LOST' and 'sky-g16' not in lost
        assert 'sat-g16' not in lost and lost['locked-satellite-count']['text'] == '7 tracked'
        gap = render('tracking-gap', 'jump-LOSS', 'view-tracking')
        assert 'tracking-prn-g16' in gap and 'track-g16' not in gap
        assert gap['tracking-prn-value-g16']['text'] == '—'
        assert gap['timeline-confirmed-loss']['text'] == 'Confirmed loss 1'
        assert gap['timeline-lock-restored']['text'] == 'Lock restored 1'
        focused_loss = render('ruler-loss', 'jump-LOSS', 'zoom-in', 'zoom-in', 'zoom-in')
        assert focused_loss['timeline-confirmed-loss']['text'] == 'Confirmed loss 1'
        assert 'timeline-lock-restored' not in focused_loss
        assert len([key for key in gap if key.startswith('track-g')]) == 7
        nav_gap = render('navigation-gap', 'jump-LOSS', 'view-navigation')
        assert nav_gap['navigation-lock-summary']['text'] == '7 locked' and 'nav-g16' not in nav_gap
        nav_keyboard = render('navigation-keyboard-help', 'view-navigation', 'nav-g03',
                              focus_help='navigation-message-info', events=[
                                  dict(t=1.15, type='key', name='Tab', shift=True),
                              ])
        assert '18 s' in nav_keyboard['navigation-message-info']['help']
        nav_tip = render('navigation-hover-help', 'view-navigation', hover='navigation-message-info')
        assert nav_tip['navigation-table-scroll']['rect'] == nav_keyboard['navigation-table-scroll']['rect']
        assert 'sky-g16' in render('reacquired', 'jump-REACQ')
        relocked = render('tracking-relocked', 'jump-REACQ', 'view-tracking')
        assert 'track-g16' in relocked and relocked['locked-satellite-count']['text'] == '8 tracked'
        assert 'clear-prn' in render('focus', 'cn0-label-g16')
        assert 'event-list' in render('events', 'events')
        for size in ('540x520', '1079x760', '1080x760', '1081x760', '1568x900'):
            name = 'commands-' + size
            base = render(name + '-base', size=size)
            assert not {'focus-layout', 'export', 'split-analysis'} & base.keys()
            commands = render(name, 'commands', size=size)
            dialog = commands['command-palette']
            assert dialog['role'] == 'dialog' and commands['command-query']['focused']
            x, y, w, h = dialog['rect']
            width, height = commands['workbench']['rect'][2:]
            assert abs(x * 2 + w - width) < 1 and w <= 560 and y >= 44 and y + h < height, name
            for k in ('command-query', 'close-commands', 'commands-scroll'):
                visible_in(commands, k, 'command-palette')
            for k in ('command-split', 'command-focus', 'command-export', 'export-signal-csv'):
                visible_in(commands, k, 'commands-scroll')
            background = {'timeline-panel', 'play', 'sky-canvas', 'analysis-views', 'cursor-time', 'nav-config'}
            background.update({'runs-dock', 'configuration-dock', 'resize-runs', 'resize-configuration'} & base.keys())
            check_same_rects(base, commands, name, background)
            assert all(commands[k]['inert'] for k in background), name
            assert commands['cursor-time']['text'] == base['cursor-time']['text']
        x, y, w, h = base['play']['rect']
        outside = render('commands-outside', 'commands', events=[
            dict(t=.8, type='tap', x=x + w / 2, y=y + h / 2)])
        assert 'command-palette' not in outside and not outside['play']['inert']
        assert outside['cursor-time']['text'] == base['cursor-time']['text']
        comparison = render('commands-return', 'experiments-toggle', 'commands',
                            events=[dict(t=1.35, type='key', name='Escape')])
        assert comparison['commands']['focused'] and not comparison['experiments-scroll']['inert']
        assert 'command-palette' not in comparison
        last = render('commands-last', 'commands', events=[dict(t=.7, type='key', name='Up')])
        visible_in(last, 'open-workspace-presets', 'commands-scroll')
        check_same_rects(commands, last, 'fixed command search', ('command-query', 'close-commands'))
        filtered = render('commands-filtered', 'commands', events=[dict(t=.6, type='key', name='Up'),
                          dict(t=1., type='type', text='CSV', every=.03)], capture_at=1.6)
        check_same_rects(commands, filtered, 'fixed command search', ('command-query', 'close-commands'))
        visible_in(filtered, 'command-export', 'commands-scroll')
        assert 'open-workspace-presets' not in filtered and filtered['command-query']['focused']
        zoomed = render('ruler-detail', *(['zoom-in'] * 8), size='1568x960', scale=2)
        assert zoomed['zoom-level']['text'] == '256×'
        assert zoomed['ruler-4005']['text'] == '4.005 s'
        assert 'timeline-event-legend' not in zoomed
        check_timeline(zoomed, 'ruler-detail', 3977, 47)
        check_timeline(render('ruler-compact', 'view-compare', size='540x520'), 'ruler-compact', 0, 12_000)
        check_timeline(render('ruler-full', 'nav-runs', 'nav-config'), 'ruler-full', 0, 12_000)
        gear = render('gear', 'commands', 'close-commands', 'open-settings')
        assert 'command-query' not in gear and 'timeline' in gear
        draft = render('draft', 'new-analysis')
        assert {'draft-prompt', 'preview-demo', 'load-settings', 'save-settings', 'choose-data', 'configuration-dock',
                'configuration-panel', 'config-section-input', 'layout-iq', 'layout-real'} <= draft.keys()
        for k in ('preview-demo', 'load-settings', 'save-settings', 'choose-data'):
            assert draft[k]['label'] and draft[k]['focusable'] and draft[k]['rect'][3] >= 28
            visible_in(draft, k, 'empty-analysis')
        assert 'draft-filename' not in draft
        assert not has_input_estimate(path, 'draft')
        assert not {'open-iq', 'configure-draft', 'archive-find', 'project-switch'} & draft.keys()
        assert draft['archive-filters']['label'] == 'Manage projects'
        menu = render('empty-project-menu', 'archive-filters')
        assert menu['project-new']['focused'] and menu['run-actions']['role'] == 'menu'
        assert not {'archive-all', 'archive-group', 'archive-favorites', 'project-list'} & menu.keys()
        closed = render('empty-project-cancel', 'archive-filters', 'project-new', 'project-cancel')
        assert closed['archive-filters']['focused'] and 'config-project-name' not in closed
        real = render('real-draft', 'new-analysis', 'layout-real', 'format-int8')
        assert real['layout-real']['label'] == 'I only' and 'zero IF' in real['real-input-note']['text']
        assert 'Doppler sign' in real['real-if-hint']['text']
        assert real['real-input-if']['color'] == real['real-if-hint']['color'] == real['config-mode']['color']
        iq = render('back-to-iq', 'new-analysis', 'layout-real', 'layout-iq', hover='layout-real')
        assert not {'real-input-note', 'real-input-if', 'real-if-hint'} & iq.keys()
        assert 'nonzero IF' in iq['layout-real']['help']
        check_real_if(render, 'en')
        def prefs(name, *taps, size='744x488', library='ui', scale=1):
            return render(name, *taps, library=library, settings=True, size=size, scale=scale)

        about_version = prefs('diagnostic-version', 'settings-about', library='diagnostic-version')['about-version']['text']
        version = about_version.split()[0].removeprefix('v')
        release = tuple(map(int, re.match(r'\d+\.\d+\.\d+', version)[0].split('.')))
        check_real_input(render, path, release)
        compact = render('compact-draft', 'nav-runs', 'new-analysis', size='800x720')
        assert 'open-iq' in compact
        assert render('play', 'play')['cursor-time']['text'] != 'T + 4.000 s'
        assert render('zoom', 'zoom-in', 'reference-time', 'next-epoch')['cursor-time']['text'] == 'T + 4.100 s'
        assert render('light', 'theme')['theme']['help'].endswith('Light')
        assert render('restored-theme', library='light')['theme']['help'].endswith('Light')
        assert not {'configuration-dock', 'runs-dock'} & render('hidden', 'nav-runs', 'nav-config').keys()
        for name, key in [('demo', 'demo-observations'), ('reference', 'reference-iq')]:
            # The reference runs off the UI thread. Advancing only settled frames can
            # exit before the worker finishes, especially in an unoptimized build.
            rendered = render(name, key, capture_at=25 if name == 'reference' else None)
            assert rendered['run-status']['text'] == 'Complete', (name, rendered['run-status'])
            with sqlite3.connect(path / (name + '.sqlite3')) as db:
                outcome, samples, detected, length = db.execute(
                    'SELECT outcome, samples, detected, length(snapshot) FROM analysis_runs').fetchone()
            assert outcome == 'Complete' and length > 0
            if name == 'reference':
                assert (samples, detected) == (160000, 1)
            # The synthetic IQ example reopens on Signal. Check the C/N₀ panel on Overview.
            replay = render('history-' + name, *(['view-overview'] if name == 'reference' else []), library=name)
            assert replay['run-status']['text'].startswith('Replay') and 'timeline' in replay
            if name == 'reference':
                # The 40 ms reference produces trial measurements before lock can be confirmed.
                with sqlite3.connect(path / (name + '.sqlite3')) as db:
                    epochs = json.loads(db.execute('SELECT snapshot FROM analysis_runs').fetchone()[0])['epochs']
                sats = [sat for epoch in epochs for sat in epoch['telemetry']['satellites']]
                assert any(sat['channel'] == 'Tracking' and sat['doppler'] is not None for sat in sats)
                assert not any(sat['channel'] == 'Healthy' for sat in sats)
                assert replay['locked-satellite-count']['text'] == '0 tracked'
                assert 'jump-TRK-START' in replay and 'jump-TRK' not in replay
                assert 'cn0-lock-empty' in replay and 'cn0-chart-g01' not in replay
                unconfirmed = render_case('unconfirmed', 'view-tracking', library=name)
                assert 'tracking-empty' in unconfirmed and 'tracking-prn-g01' not in unconfirmed
                raw = render_case('unconfirmed-raw', 'view-tracking', 'tracking-raw-toggle', library=name)
                assert 'track-raw-g01' in raw and 'tracking-history' not in raw
                elements = json.loads((path / 'unconfirmed-raw.tree.json').read_bytes())['elements']
                assert any(e.get('text') == 'Trial' and 'track-raw-g01' in e['path'].split('/')[:-1]
                           for e in elements)
                nav_empty = render_case('navigation-unconfirmed', 'view-navigation', library=name)
                assert nav_empty['navigation-lock-summary']['text'] == '0 locked'
                assert not any(key.startswith('nav-g') for key in nav_empty)
        check_sparse_replay(render_case, path)

        current_ui = not legacy_update_controls(version)
        sliding = release >= (0, 8, 6)
        check_run_actions(render, path, current_ui)
        if current_ui:
            check_overview_history(render_case, path)
        check_inspector(render_case, path, quality=current_ui, release=release)
        check_workspace(render, render_case, path, release)
        check_research(render, path)
        check_palettes(render, prefs)
        check_event_analysis(render_case, prefs, path, recording)

        for language, settings_label in [('en', 'Settings…'), ('zh', '设置…')]:
            backgrounds = set()
            for scheme in ('light', 'dark'):
                case = f'partitions-{language}-{scheme}'
                settings = prefs(case + '-settings', 'language-' + language, 'settings-appearance', 'scheme-' + scheme, library=case)
                backgrounds.add(settings['settings-window']['fill'])
                for size in ('540x520', '1568x900'):
                    name = case + '-' + size
                    screen = render(name, size=size, library=case)
                    assert screen['open-settings']['label'] == settings_label, name
                    assert screen['workbench']['fill'] == settings['settings-window']['fill'], name
                    check_partitions(screen, name)
                    check_timeline(screen, name, 0, 12_000)
                    if current_ui:
                        scan = render_case(name + '-acquisition', 'view-acquisition', size=size, library=case)
                        track = render_case(name + '-tracking', 'view-tracking', 'tracking-prn-g16',
                                            size=size, library=case, hover='workbench-logo', dwell=0.1)
                        check_analysis_sections(path, name, screen, scan, track, size == '1568x900')
                        check_button_styles(render_case, name, case, size, settings, scan)
                        check_settings_motion(render_case, name, case, size, screen)
                        check_page_motion(render_case, name, case, size, screen, sliding)
                        for key, end in [('acquisition-scan-ratio', '3.20×'), ('acquisition-scan-threshold', '3.00×')]:
                            visible_in(scan, key, 'Acquisition')
                            assert scan[key]['text'].endswith(end) and not scan[key].get('textCut'), name
                        assert track['tracking-prn-group-g16']['borderColor'] != track['tracking-prn-group-g03']['borderColor']
                        assert track['tracking-selected-value']['text'] == '36.2', name
                        value, unit = track['tracking-selected-value'], track['tracking-selected-unit']
                        assert unit['text'] == 'dB-Hz' and value['color'] != unit['color'], name
                        for prop in ('size', 'weight'):
                            assert value['textStyle'][prop] > unit['textStyle'][prop], (name, prop)
                        for key in ('tracking-selected-unit', 'tracking-selected-value'):
                            visible_in(track, key, 'tracking-history-heading')
                            assert not track[key].get('textCut'), (name, key)
                    for n in (1, 2):
                        toggled = render_case(f'{name}-toggle-{n}', *(['nav-runs'] * n), size=size, library=case)
                        check_same_rects(screen, toggled, name, ('workbench-logo', 'workbench-name'))
                        assert toggled['signal-heading']['text'] == screen['signal-heading']['text']
                        assert toggled['nav-runs']['expanded'] == (screen['nav-runs']['expanded'] ^ (n == 1))
            assert len(backgrounds) == 2, language

        start = render('launch-start', size='540x520', launch_at=0.05)
        pause = render('launch-pause', size='540x520', launch_at=0.40)
        sweep = render('launch-sweep', size='540x520', launch_at=0.95)
        held = render('launch-held', launch_at=1.92)
        assert start['launch-star']['rect'] == pause['launch-star']['rect'] != sweep['launch-star']['rect']
        assert held['launch-wordmark']['text'] == 'GNSScope'
        assert held['launch-star']['rect'][2] > sweep['launch-star']['rect'][2]
        if MACOS:
            assert sweep['skip-launch']['rect'][1] >= 44
        # Match the visible SVG canvas, not the smaller titlebar layout slot.
        for size, scale in (('540x520', 1), ('1080x760', 2), ('1568x900', 1)):
            mid = render('flight-' + size, size=size, scale=scale, launch_at=2.45)
            dock = render('land-' + size, size=size, scale=scale, launch_at=2.78)
            x, y, w, h = mid['launch-mark']['rect']
            gx, gy, gw, gh = dock['workbench-glyph']['rect']
            ax, ay, aw, ah = mid['launch-art']['rect']
            assert gx + gw / 2 < x + w / 2 < ax + aw / 2, size
            assert gy + gh / 2 < y + h / 2 < ay + ah / 2, size
            assert gw < w < held['launch-mark']['rect'][2] and w == h, size
            assert 0 < mid['launch-backdrop']['layerOpacity'] < 1, size
            assert dock['launch-backdrop']['layerOpacity'] == 0, size
            for frame in (mid, dock):
                assert frame['workbench-glyph']['layerOpacity'] == 0, size
                assert frame['launch-mark']['layerOpacity'] == 1, size
            assert dock['launch-mark']['rect'] == dock['workbench-glyph']['rect'], size
        for screen in (render('launch-end', launch_at=2.95),
                       render('launch-skip-flight', 'skip-launch', launch_at=2.6, first_tap=2.45),
                       render('launch-esc', launch_at=0.6, escape=True),
                       render('launch-skip', 'skip-launch', launch_at=0.6)):
            assert 'launch-screen' not in screen and 'open-iq' not in screen
            assert screen['workbench-glyph']['layerOpacity'] == 1
            assert screen['cursor-time']['text'] == 'T + 4.000 s'
        seed = render('launch-seed', 'demo-observations', 'next-epoch')
        assert seed['cursor-time']['text'] == 'T + 4.100 s'
        for size in ('540x520', '1568x900'):
            for at in (1.92, 2.95):
                # Reopen the same library. render_case intentionally omits saved cursors.
                restored = render(f'launch-restore-{size}-{at}', size=size, library='launch-seed', launch_at=at)
                assert ('launch-screen' in restored) == (at == 1.92)
                assert restored['current-run-1']['text'] == '#1'
                assert restored['cursor-time']['text'] == seed['cursor-time']['text']
        prefs('disable-launch', 'pref-launch', library='motion')
        assert 'launch-screen' not in render('motion-off', library='motion', launch_at=0.6)
        prefs('enable-launch', 'pref-launch', 'language-zh', 'settings-appearance', 'scheme-light', library='motion')
        assert render('motion-on', library='motion', launch_at=0.6)['skip-launch']['label'] == '跳过开屏动画'

        default = prefs('settings')
        assert default['settings-title']['text'] == 'Settings'
        assert prefs('appearance-default', 'settings-appearance')['active-accent']['text'] == 'Teal'
        prefs('small-settings', size='490x400')
        for language in ('en', 'zh'):
            for scheme in ('light', 'dark'):
                lib = f'credits-{language}-{scheme}'
                for size in ('744x488', '490x400'):
                    view = prefs(lib + '-' + size, 'language-' + language, 'settings-appearance',
                                 'scheme-' + scheme, 'settings-about', size=size, library=lib)
                    assert view['about-author-title']['text'] == ('作者' if language == 'zh' else 'Author')
                    retina = prefs(lib + '-' + size + '-2x', 'settings-about', size=size, library=lib, scale=2)
                    assert retina['about-sky']['rect'] == view['about-sky']['rect']
                    assert retina['settings-heading']['label'] == view['settings-heading']['label']
                for key in ('about-author', 'about-repository'):
                    prefs(lib + '-' + key, 'settings-about', key, library=lib, size='490x400')
        for language, scheme, title, check in [('en', 'dark', 'About GNSScope', 'Check for updates'),
                                               ('zh', 'light', '关于 GNSScope', '检查更新')]:
            case = f'about-{language}'
            general = prefs(case + '-initial', 'language-' + language, 'settings-appearance', 'scheme-' + scheme, library=case)
            about = prefs(case, 'settings-about', size='490x400', library=case)
            assert about['settings-window']['fill'] == general['settings-window']['fill']
            assert about['settings-heading']['label'] == title
            assert all(about[k]['focusable'] for k in ('about-copy', 'about-notes', 'about-updates'))
            updates = prefs(case + '-updates', 'settings-about', 'about-updates', 'pref-auto-update', size='490x400', library=case)
            assert updates['update-check']['label'] == check and 'proxy-disclosure' not in updates
            legacy = legacy_update_controls(about['about-version']['text'].split()[0].removeprefix('v'))
            assert ('pref-auto-install' in updates) == legacy and 'update-manual' not in updates
            assert updates['pref-auto-update']['role'] == 'switch' and updates['pref-auto-update']['focusable']
            query = "SELECT value FROM workbench_preferences WHERE name='interface'"
            def saved_ui():
                return json.loads(research_rows(path / (case + '.sqlite3'), query)[0][0])
            assert saved_ui()['auto_update'] and not saved_ui().get('auto_install') and saved_ui()['update_route'] == 'GitHub'
            assert ('auto_install' in saved_ui()) == legacy
            toggle = ['pref-auto-install'] if legacy else []
            proxy = prefs(case + '-proxy', 'settings-updates', 'route-gh-proxy', *toggle, size='490x400', library=case)
            assert 'gh-proxy.com' in proxy['proxy-disclosure']['text'] and 'update-manual' not in proxy
            assert saved_ui().get('auto_install', False) == legacy
            restart = prefs(case + '-restored', 'settings-updates', library=case)
            assert 'proxy-disclosure' in restart and saved_ui()['update_route'] == 'GhProxy'
            back = prefs(case + '-restart', 'settings-updates', 'pref-auto-update', 'route-github', 'settings-general', library=case)
            assert back['settings-title']['text'] == general['settings-title']['text']
            assert not saved_ui()['auto_update'] and not saved_ui().get('auto_install') and saved_ui()['update_route'] == 'GitHub'
        colors = set()
        for accent in ('blue', 'green', 'rose', 'violet', 'teal'):
            selected = prefs('accent-' + accent, 'settings-appearance', 'accent-' + accent)
            assert selected['active-accent']['text'].lower() == accent
            colors.add(selected['accent-' + accent]['borderColor'])
        assert len(colors) == 5
        prefs('system', 'settings-appearance', 'scheme-system')
        assert render('system-main', library='ui')['theme']['help'].endswith('System')
        changed = prefs('settings-zh', 'language-zh', 'pref-events', 'settings-appearance', 'scheme-light', 'accent-violet')
        assert changed['settings-title']['text'] == '设置'
        assert changed['active-accent']['text'] == '紫藤'
        assert prefs('restored-settings')['settings-title']['text'] == '设置'
        zh = render('zh-main', library='ui')
        assert zh['workbench']['fill'] == changed['settings-window']['fill'] != default['settings-window']['fill']
        assert zh['nav-runs']['fill'] != tools['nav-runs']['fill']
        tip = render_case('zh-export-tip', 'view-observations', hover='export', library='ui')['export']['help']
        assert '导出' in tip and 'CSV' in tip and modifier + 'E' in ''.join(tip.split())
        assert '设置' in render_case('zh-tip-compact', hover='open-settings', size='540x520', library='ui')['open-settings']['help']
        assert zh['theme']['help'].endswith('浅色') and zh['cn0-read-g16']['text'] == '36.2'
        nav_min = render_case('zh-navigation-min', 'view-navigation', library='ui', size='540x520',
                         hover='navigation-message-info')
        assert nav_min['navigation-lock-summary']['text'] == '锁定 8 颗'
        assert '18 秒' in nav_min['navigation-message-info']['help']
        x, y, w, h = nav_min['navigation-table-scroll']['rect']
        _, page_y, _, page_h = nav_min['Navigation']['rect']
        visible_top = max(y, page_y)
        visible_bottom = min(y + h, page_y + page_h)
        _, first_y, _, first_h = nav_min['nav-g03']['rect']
        assert visible_top <= first_y and first_y + first_h <= visible_bottom + TOLERANCE
        _, last_y, _, last_h = nav_min['nav-g31']['rect']
        overflow = last_y + last_h - visible_bottom
        if overflow > TOLERANCE:
            nav_min = render_case('zh-navigation-min-last-row', 'view-navigation', library='ui', size='540x520',
                             events=[dict(t=0.52, type='scroll', x=x + w / 2,
                                          y=(visible_top + visible_bottom) / 2, dy=-(overflow + 2))])
            _, y, _, h = nav_min['navigation-table-scroll']['rect']
            _, page_y, _, page_h = nav_min['Navigation']['rect']
            _, last_y, _, last_h = nav_min['nav-g31']['rect']
        assert y <= last_y and last_y + last_h <= y + h + TOLERANCE
        assert page_y <= last_y and last_y + last_h <= page_y + page_h + TOLERANCE
        assert last_y + last_h < nav_min['timeline-controls']['rect'][1]
        zh_measure = render_case('zh-measure-min', *tracking, 'tracking-history-expand',
                                 'tracking-history-mark-a', size='540x520', library='ui',
                                 events=mark_interval(dict(type='tap', key='tracking-history')))
        assert zh_measure['tracking-history-mark-a']['label'] == '设置游标 A'
        assert zh_measure['tracking-history-measure-a-value']['text'] == '36.2 dB-Hz'
        assert zh_measure['tracking-history-measure-b-value']['text'] == '—'
        assert zh_measure['tracking-history-delta-time']['text'] == '2 s'
        assert zh_measure['tracking-history-delta-value']['text'] == '—'
        assert zh_measure['tracking-history-interval-count']['text'] == '12'
        assert zh_measure['cursor-time']['text'] == 'T + 4.000 s'
        _, scroll_y, _, scroll_h = zh_measure['expanded-chart-scroll']['rect']
        for part in ('measure-a-value', 'measure-b-value', 'interval-stats'):
            _, y, _, h = zh_measure['tracking-history-' + part]['rect']
            assert scroll_y <= y and y + h <= scroll_y + scroll_h + TOLERANCE, part
        assert 'event-legend' not in zh and zh['source-type']['text'] == '模拟数据'
        tabs = dict(overview='总览', iq='信号', acquisition='捕获', tracking='跟踪', navigation='导航',
                    observations='观测量', position='定位', compare='对比')
        for key, title in tabs.items():
            page = render_case('zh-' + key, 'view-' + key, library='ui')
            assert page['view-' + key]['label'] == title and page['cursor-time']['text'] == 'T + 4.000 s'
        assert render_case('zh-lost', 'jump-LOSS', library='ui')['cn0-read-g16']['text'] == '失锁'
        zh_draft = render_case('zh-new', 'new-analysis', 'layout-real', library='ui')
        assert zh_draft['choose-data']['label'] == '选择录制文件…'
        assert zh_draft['layout-real']['label'] == '仅 I 路' and '零中频' in zh_draft['real-input-note']['text']
        assert '多普勒正负' in zh_draft['real-if-hint']['text']
        assert not json.loads((path / 'zh-new.tree.json').read_bytes()).get('tooltip')
        check_real_if(render_case, 'zh', library='ui')
        compact = render_case('zh-compact', size='540x520', library='ui')
        assert compact['open-settings']['label'] == '设置…'
        visible_in(compact, 'sky-canvas', 'Overview')
        render_case('zh-tab-help', keyboard_focus=True, library='ui', size='540x520')
        marked = render_case('zh-compact-marker', 'reference-time', 'next-epoch', 'zoom-in', size='540x520', library='ui')
        assert marked['timeline-controls']['rect'][3] <= 30
        assert marked['reference-time']['help'] == '清除 A'
        assert marked['cursor-time']['text'] == 'T + 4.100 s'
        assert marked['reference-delta']['text'] == 'Δt +0.100 s'
        assert prefs('english', 'language-en')['settings-title']['text'] == 'Settings'
        reset = prefs('defaults', 'settings-reset', 'settings-appearance')
        assert reset['active-accent']['text'] == 'Teal'
        original = render('defaults-main', library='ui')
        assert original['theme']['help'].endswith('Dark') and 'event-legend' in original
        prefs('disable-reopen', 'pref-restore', library='demo')
        assert render('no-reopen', library='demo')['run-status']['text'] == 'Preview'
        prefs('enable-reopen', 'pref-restore', library='demo')
        assert render('reopen', library='demo')['run-status']['text'].startswith('Replay')
        with sqlite3.connect(path / 'demo.sqlite3') as db:
            assert db.execute('SELECT COUNT(*) FROM analysis_runs').fetchone()[0] == 1
        print(f'{count} native rendering checks passed')


if __name__ == '__main__':
    main()
