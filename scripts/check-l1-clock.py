"""Check automatic, recording-date and manual L1 C/A time against the same samples."""
import argparse
from datetime import datetime, timedelta
from importlib import import_module
import json
import os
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


def compare(first, second, conflict=False):
    require(second['outcome'] == 'Complete' and first['samples'] == second['samples'], 'Incomplete recording')
    rows = [json.loads(record['snapshot'])['epochs'] for record in (first, second)]
    times = set()
    fix_snapshots = 0
    require(len(rows[0]) == len(rows[1]), 'Different numbers of snapshots')
    for a, b in zip(*rows):
        require(a['start_sample'] == b['start_sample'], 'Different sample indices')
        p, q = a['telemetry']['position'], b['telemetry']['position']
        if not p:
            require(q is None, 'Reference changed fix coverage')
            continue
        require(p.pop('gps_week_mod_1024') == WEEK % 1024 and p.pop('gps_week') is None
                and p.pop('utc') is None, 'Unresolved time was promoted to a calendar date')
        if conflict:
            require(q and q.pop('week_conflict') and q.pop('gps_week') is None and q.pop('utc') is None,
                    'Conflicting metadata supplied an absolute time')
        else:
            require(q and q.pop('gps_week') == WEEK and q.pop('utc') == stamp(p['gps_time']), 'Wrong clock')
        require(p == q, ('Unexpected change to solution', a['start_sample']))
        times.add(p['gps_time'])
        fix_snapshots += 1
    require(len(times) == 63 and fix_snapshots == 489 and rows[1][-1]['telemetry']['position'],
            'Unexpected fix coverage')
    return dict(fixes=len(times), snapshots=len(rows[0]), fix_snapshots=fix_snapshots,
                first=stamp(min(times)), last=stamp(max(times)))


def start(rid):
    return ['start-analysis', ui.wait(f'record-{rid}'), f'record-{rid}', ui.wait(f'replay-view-{rid}'), 'last-epoch']


def readout(tree, key, expected):
    prefix = ui.screen(tree)[key]['path'] + '/'
    require(any(e['path'].startswith(prefix) and e.get('text') == expected and not e.get('textCut')
                for e in tree['elements']), f'{key} missing {expected}')


def check_dates(app, iq, draft, original, result):
    app.run('english-again', ['language-en'], settings=True)
    date = 'config-recording-date'
    preset = app.root/'date'/'date.json'
    prepare = ui.draft(iq, 'l1')[:-2]
    steps = prepare + [ui.reveal_setting(draft, 'week-source'), 'week-source', 'week-source-date',
                       date, dict(type='type', text='2026-06-30'), 'pick-recording-date',
                       'calendar-next-month', 'calendar-2026-07-01', ui.shot('chosen'),
                       'save-settings', ui.dialog(preset)]
    selected = app.run('date', steps + start(3), size=WIDE)
    require(ui.labels(selected['chosen'])[date] == '2026-07-01', 'Calendar selection lost')
    readout(selected['chosen'], 'reference-week-preview', '2425')
    check_overview(selected['final'], str(WEEK), result['last'])
    saved = json.loads(preset.read_bytes())
    dated = ui.table(app.db)[3]
    require(saved['version'] == 19 and saved['receiver'] == json.loads(dated['settings'])
            and saved['receiver']['recording_time'] == {'Date': '2026-07-01'}, 'Wrong date preset')
    require(compare(original, dated) == result, 'Approximate date changed fixes')
    replay = app.run('restore-date', [ui.wait('replay-view-3'), 'configuration-tab', ui.shot('snapshot'),
                     'new-analysis', 'load-settings', ui.dialog(preset)], size=WIDE)
    readout(replay['snapshot'], 'snapshot-week-source', 'Recording date')
    readout(replay['snapshot'], 'snapshot-recording-date', '2026-07-01')
    readout(replay['snapshot'], 'snapshot-gps-week-reference', '2425')
    require(date not in ui.screen(replay['snapshot']) and ui.labels(replay['final'])[date] == '2026-07-01',
            'Read-only date or preset did not survive restart')

    # Keep the original recording and its INI intact. The links point at the
    # same samples, with a plausible lock and one exactly a week late.
    sidecars = app.root/'sidecars'
    sidecars.mkdir()
    auto = app.root/'auto'/'auto.json'
    for rid, day in [(4, '07'), (5, '14')]:
        name = 'auto' if rid == 4 else 'conflict'
        source = sidecars/(name+'.dat')
        source.symlink_to(os.path.relpath(iq, sidecars))
        lock = f'2026-09-{day} 08:12:48'
        ini = iq.with_suffix('.ini').read_text().replace('[notes]', '[notes]\nUTC_LOCK_TIME='+lock)
        source.with_suffix('.ini').write_text(ini)
        steps = ui.draft(source, 'l1')[:-2] + [ui.shot('detected')]
        if rid == 4:
            steps += ['save-settings', ui.dialog(auto)]
        views = app.run(name, steps + start(rid), size=WIDE)
        readout(views['detected'], 'reference-week-preview', str(WEEK+rid-4))
        require(lock in ui.labels(views['detected'])['week-source-description'], 'Wrong INI source')
        row = ui.table(app.db)[rid]
        require(json.loads(row['settings'])['recording_time'] == {'UtcLockTime': lock.replace(' ', 'T')},
                'Recorded source missing')
        require(compare(original, row, rid == 5) == result, 'INI changed the selected positions')
        if rid == 4:
            check_overview(views['final'], str(WEEK), result['last'])
            require(json.loads(auto.read_bytes())['receiver'] == json.loads(original['settings']),
                    'Automatic preset contains a recording-specific reference')
        else:
            check_overview(views['final'], '—', 'Week conflict')
    views = app.run('restore-auto', ['record-4', ui.wait('replay-view-4'), 'last-epoch', 'configuration-tab',
                    ui.shot('snapshot'), 'copy-config', ui.shot('copied'), 'open-iq', ui.dialog(iq),
                    'load-settings', ui.dialog(auto)], size=WIDE)
    readout(views['snapshot'], 'snapshot-week-source', 'Auto')
    readout(views['snapshot'], 'snapshot-gps-week-reference', str(WEEK))
    readout(views['copied'], 'reference-week-preview', str(WEEK))
    require('UTC_LOCK_TIME' in ui.labels(views['snapshot'])['week-source-description']
            and 'reference-week-preview' not in ui.screen(views['final']), 'INI leaked into another recording')


def exercise(app, iq):
    app.run('english', ['language-en'], settings=True)
    prepare = ui.draft(iq, 'l1')[:-2]
    first = app.run('broadcast', prepare + [ui.shot('draft')] + start(1), size=WIDE)
    check_overview(first['final'], '387 (10-bit)', 'Need reference week')
    field = 'config-gps-week-reference'
    require(ui.labels(first['draft'])['week-source-value'] == 'Auto' and field not in ui.screen(first['draft'])
            and 'reference-week-preview' not in ui.screen(first['draft']), 'Unexpected default reference')
    preset = app.root/'anchored'/'reference.json'
    steps = prepare + [ui.reveal_setting(first['draft'], 'week-source'), 'week-source', 'week-source-manual',
                       field, dict(type='type', text=str(WEEK)),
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
    readout(snapshot, 'snapshot-week-source', '手动参考周')
    row = ui.screen(snapshot)['snapshot-gps-week-reference']
    require(field not in ui.screen(snapshot) and any(e['path'].startswith(row['path'] + '/')
            and e.get('text') == str(WEEK) for e in snapshot['elements']), 'Missing read-only reference')
    replay = app.run('restore', ['record-1', ui.wait('replay-view-1'), 'last-epoch', ui.shot('without'),
                                 'new-analysis', 'load-settings', ui.dialog(preset)], size=WIDE)
    check_overview(replay['without'], '387 (10 位)', '需参考周')
    require(ui.labels(replay['final'])[field] == str(WEEK), 'Preset did not restore the reference')
    check_dates(app, iq, first['draft'], records[1], result)
    result['cases'] = ['no-date', 'manual', 'date', 'ini', 'conflict']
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
