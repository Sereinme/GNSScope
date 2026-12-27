"""Check the LabSat L1 C/A clock with and without an explicit rollover reference."""
import argparse
from datetime import datetime, timedelta
from importlib import import_module
import json
from pathlib import Path

from qa_common import LABSAT, LABSAT_L1_SHA256, digest, fresh_directory, replay_metadata, require, save

ui = import_module('check-l5-workbench')
WEEK = 2435  # Explicit test input. The three LabSat INI dates disagree with the signal.
WIDE = (1568, 900)


def stamp(sow):
    utc = datetime(1980, 1, 6) + timedelta(weeks=WEEK, seconds=-18, milliseconds=round(sow * 1000))
    return utc.isoformat(' ', timespec='milliseconds')


def check_overview(tree, week, utc):
    screen = ui.screen(tree)
    prefix = screen['pvt-week']['path'] + '/'
    values = [e for e in tree['elements'] if e['path'].startswith(prefix) and e.get('text')]
    require(values[-1]['text'] == week and not values[-1].get('textCut'), values[-1])
    clock = screen['pvt-utc']
    require(clock['text'] == utc and not clock.get('textCut') and clock.get('help'), clock)


def compare(first, second):
    rows = [json.loads(record['snapshot'])['epochs'] for record in (first, second)]
    times = set()
    require(len(rows[0]) == len(rows[1]), 'Different numbers of snapshots')
    for a, b in zip(*rows):
        require(a['start_sample'] == b['start_sample'], 'Different sample indices')
        p, q = a['telemetry']['position'], b['telemetry']['position']
        if not p:
            require(q is None, 'Reference changed fix coverage')
            continue
        require(p.pop('gps_week_mod_1024') == WEEK % 1024 and p.pop('gps_week') is None
                and p.pop('utc') is None, 'Unresolved time was promoted to a calendar date')
        require(q and q.pop('gps_week') == WEEK and q.pop('utc') == stamp(p['gps_time']) and p == q,
                ('Unexpected change to solution', a['start_sample']))
        times.add(p['gps_time'])
    require(len(times) == 63 and rows[1][-1]['telemetry']['position'], 'Unexpected fix coverage')
    return dict(fixes=len(times), snapshots=len(rows[0]), first=stamp(min(times)), last=stamp(max(times)))


def start(rid):
    return ['start-analysis', ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'), 'last-epoch']


def exercise(app, iq):
    app.run('english', ['language-en'], settings=True)
    prepare = ui.draft(iq, 'l1')[:-2]
    first = app.run('broadcast', prepare + [ui.shot('draft')] + start(1), size=WIDE)
    check_overview(first['final'], '387 (10-bit)', 'Need reference week')
    field = 'config-gps-week-reference'
    require(ui.labels(first['draft'])[field] == '', 'Unexpected default reference')
    preset = app.root/'anchored'/'reference.json'
    steps = prepare + [ui.reveal_setting(first['draft'], field), field, dict(type='type', text=str(WEEK)),
                       'save-settings', ui.dialog(preset), ui.shot('typed')]
    second = app.run('anchored', steps + start(2), size=WIDE)
    require(ui.labels(second['typed'])[field] == str(WEEK), 'Missing typed reference')
    records = ui.table(app.db)
    for record in records.values():
        require(record['outcome'] == 'Complete' and record['samples'] * 2 == iq.stat().st_size
                and json.loads(record['source'])['File'] == dict(path=str(iq), format='Int8'), 'Incomplete recording')
    cfg = json.loads(records[2]['settings'])
    saved = json.loads(preset.read_bytes())
    require(saved['version'] == 18 and saved['receiver'] == cfg and cfg.pop('gps_week_rollover_reference') == WEEK
            and cfg == json.loads(records[1]['settings']), 'Unexpected settings change')
    result = compare(records[1], records[2])
    check_overview(second['final'], str(WEEK), result['last'])
    for lang, width in [('en', 1080), ('zh', 540), ('zh', 1568)]:
        if width == 540:
            app.run('chinese', ['language-zh'], settings=True)
        views = app.run(f'restart-{lang}-{width}', [ui.wait('replay-view-2'), ui.shot('overview'),
                        'first-epoch', ui.shot('empty'), 'last-epoch', 'view-position', ui.shot('position'),
                        'view-navigation', ui.shot('navigation'), 'view-overview'], size=(width, 520 if width < 1568 else 900))
        check_overview(views['overview'], str(WEEK), result['last'])
        check_overview(views['empty'], '—', '—')
        nav = ui.screen(views['navigation'])['navigation-utc']
        require(nav['text'] == result['last'] and not nav.get('textCut'), 'Wrong navigation time')
        require(any(e.get('text') == result['last'] and not e.get('textCut') and 'position-utc/' in e['path']
                    for e in views['position']['elements']), 'Wrong position time')
        if width >= 1080:
            inspector = ui.screen(views['position'])
            require(inspector['inspector-utc']['text'] == result['last'] and not inspector['inspector-utc'].get('textCut')
                    and inspector['inspector-gps-week']['text'] == str(WEEK), 'Wrong inspector time')
    snapshot = app.run('settings', [ui.wait('replay-view-2'), 'configuration-tab'], size=WIDE)['final']
    row = ui.screen(snapshot)['snapshot-gps-week-reference']
    require(field not in ui.screen(snapshot) and any(e['path'].startswith(row['path'] + '/')
            and e.get('text') == str(WEEK) for e in snapshot['elements']), 'Missing read-only reference')
    replay = app.run('restore', ['record-1', ui.wait('replay-view-1'), 'last-epoch', ui.shot('without'),
                                 'new-analysis', 'load-settings', ui.dialog(preset)], size=WIDE)
    check_overview(replay['without'], '387 (10 位)', '需参考周')
    require(ui.labels(replay['final'])[field] == str(WEEK), 'Preset did not restore the reference')
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    iq = LABSAT/'File_L1C(A).dat'
    ini = replay_metadata(iq)
    require(digest(iq) == LABSAT_L1_SHA256, 'Expected the full LabSat 4 L1 recording')
    out = fresh_directory(args.out)
    report = dict(passed=False, binary_sha256=digest(binary), iq_sha256=LABSAT_L1_SHA256,
                  ini_sha256=digest(ini), reference=WEEK)
    try:
        report['comparison'] = exercise(ui.Desktop(out/'workbench', binary, report), iq)
        report['passed'] = True
    finally:
        save(out/'summary.json', report)


if __name__ == '__main__':
    main()
