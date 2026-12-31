#!/usr/bin/env python3
"""Compare single-channel CM prompts with S1 and check packed/unpacked file clocks."""

import argparse
from collections import Counter
from dataclasses import replace
import hashlib
import json
import math
from pathlib import Path

from blood_qa import CASES, DATA, ROOT, require, run, table


PERIOD = 204_600
S1 = DATA/'reference/s1/CM_28.csv'
S1_SHA256 = '68088ec6faa6484009ef1620b15820c96b8cb16e9f6d996512e9a9a109a5434e'


def check_clock(epochs, prn):
    total = epochs[-1]['sample']
    require(len(epochs) == (total+PERIOD-1)//PERIOD, 'CM publication count')
    states = Counter()
    events = []
    key = dict(prn=prn, part='Cm')
    for i, epoch in enumerate(epochs, 1):
        row, = epoch['rows']
        ch = row['data']
        require(epoch['sample'] == min(i*PERIOD, total) and epoch['total'] == total, 'CM publication clock')
        require(row['prn'] == prn and ch['key'] == key and row['pilot'] is None and row.get('cm') is None,
                'wrong preview channel')
        require(epoch['locks'] == int(ch['state'] == 'Locked') and not epoch['pvt_due'] and
                not (row['used'] or row['range'] is not None or epoch['ranges'] or epoch['frames'] or
                     epoch['symbols'] or epoch['fix'] or epoch['nav_global']['ephemerides']), 'CM navigation output')
        states[ch['state']] += 1
        for event in epoch['events']:
            require(event['key'] == key and event['sample'] < event['decision'] <= epoch['sample'] and
                    event['decision'] > (i-1)*PERIOD and (not events or event['decision'] >= events[-1]['decision']),
                    'CM decision clock')
            if event['kind'] != 'Search':
                require(event['delay'] == event['sample'] % PERIOD and math.isfinite(event['ratio']) and
                        event['ratio'] >= 0, 'CM event measurement')
            events.append(event)
    return dict(publications=len(epochs), samples=total, states=states, events=Counter(e['kind'] for e in events)), events


def sky(epochs, events):
    # The first publication precedes acquisition. A short final publication
    # may repeat the previous prompt. Compare each completed integration once.
    require([(e['kind'], e['sample'], e['decision']) for e in events] ==
            [('Acquired', 32_285, 409_200), ('Locked', 441_485, 646_085)], 'G28 lock sequence')
    prompts = []
    for epoch in epochs:
        ch = epoch['rows'][0]['data']
        value = ch['reading']
        if not value:
            require(not prompts and ch['state'] == 'Search', 'missing G28 reading')
            continue
        if prompts and prompts[-1]['reading']['end'] == value['end']:
            require(ch == prompts[-1] and epoch is epochs[-1], 'stale G28 prompt')
            continue
        require(value['origin'] < value['end'] <= epoch['sample'], 'CM integration clock')
        prompts.append(ch)
    require(len(prompts) == 5482, 'G28 CM coverage')
    errors = []
    for i, (ch, ref) in enumerate(zip(prompts, table(S1), strict=True)):
        value = ch['reading']
        origin = round(value['origin'])
        require(origin//PERIOD == i == int(ref['block']) and ch['segment'] == 1, 'G28 code period')
        require(ch['state'] == ('Trial' if i < 2 else 'Locked'), 'G28 lock continuity')
        if i < 2:
            continue
        sample = abs(origin-int(ref['sample']))
        hz = abs(value['hz']-float(ref['estimate_hz']))
        require(sample <= 1 and hz < 2.5, ('G28 S1 difference', i, sample, hz))
        errors.append((sample, hz))
    return dict(integrations=len(prompts), locked_compared=len(errors), max_sample_difference=max(x for x, _ in errors),
                max_hz_difference=max(y for _, y in errors), reference_sha256=S1_SHA256)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    parser.add_argument('--plan', action='store_true')
    args = parser.parse_args()
    packed = DATA/CASES['l2c-packed'].path
    paths = [args.binary, S1, DATA/CASES['s4'].path, packed, packed.with_suffix('.dat'), packed.with_suffix('.ini')]
    missing = [str(path) for path in paths if not path.is_file()]
    require(not missing, ('missing', missing))
    require(hashlib.sha256(S1.read_bytes()).hexdigest() == S1_SHA256, 'unexpected S1 reference')
    if args.plan:
        print('cm-sky ready\ncm-packed ready')
        return
    for name, source, prn in [('cm-sky', 's4', 28), ('cm-packed', 'l2c-packed', 2)]:
        case = replace(CASES[source], prns=f'G{prn:02}', options='--preview')
        epochs, digest, _ = run(args.binary, case, [], 4)
        report, events = check_clock(epochs, prn)
        if name == 'cm-sky':
            report.update(sky(epochs, events))
        else:
            require(len(epochs) == 10_000 and report['states']['Locked'] > 9000, 'incomplete packed trial')
            case = replace(case, path=str(Path(case.path).with_suffix('.dat')))
            report.update(packed_pair=True)
        del epochs
        other, check, _ = run(args.binary, case, ['--serial', '--chunk-ms', '17'], 1)
        del other
        require(digest == check, (name, 'CM recording or scheduler mismatch'))
        print(json.dumps(dict(case=name, prn=prn, sha256=digest, **report), allow_nan=False), flush=True)


if __name__ == '__main__':
    main()
