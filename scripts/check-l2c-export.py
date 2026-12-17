"""Read-only GPS-L2C LabSat export check. Print a JSON report to stdout.

Use --desktop l2c.csv --epochs epochs-4.csv --obs obs-4.csv and add --dropout
for the 50–52 s interruption. The core's observation code_sow is desktop
tx_sow. Core tx_sow is a separate, corrected time with no desktop column.
Round 4 has no desktop sigma. Use --require-sigma to disallow that schema.
"""

import argparse
import csv
import json
import math
import re
import sys
from collections import Counter
from decimal import Decimal, InvalidOperation
from pathlib import Path


# Both acceptance recordings have the same duration, PRN roster and cadence.
# Check independently of the three inputs to catch coordinated truncation.
RATE = 10_230_000
STEP = RATE // 5
SAMPLES = 1_121_845_248
COUNT = (SAMPLES + STEP - 1) // STEP
PRNS = (3, 10, 25, 26, 28, 29, 31, 32)
DESKTOP = (
    'signal epoch sample processed_samples status gps_week gps_sow lat_deg lon_deg height_m '
    'x_m y_m z_m vx_mps vy_mps vz_mps clock_bias_s clock_drift_sps n_sats gdop pdop hdop '
    'vdop tdop residual_rms_m prn cm_locked cl_locked cl_phase frames message_type ephemeris '
    'pseudorange_m doppler_hz cn0_dbhz used residual_m receiver_week receiver_sow tx_week '
    'tx_sow next_tow_s week toe_s jitter_chips residual_mps east_mps north_mps up_mps '
    'segment symbol_sample frame_start_sample ratio soft'
).split()
EPOCHS = (
    'sample processed_samples status cm cl frames eph measurements rx_week rx_sow gps_week '
    'gps_sow x_m y_m z_m lat_deg lon_deg height_m clock_bias_s n prns rms_m gdop pdop hdop '
    'vdop vx_mps vy_mps vz_mps clock_drift_sps'
).split()
OBS = (
    'sample prn symbol_sample segment cm cl cl_phase cn0_dbhz doppler_hz ratio soft frames '
    'type frame_start next_tow_s week toe_s code_week code_sow tx_sow pseudorange_m used '
    'residual_m az_rad el_rad iono_m tropo_m sigma_m residual_mps jitter_cm_chips'
).split()
AGGREGATES = 'cm cl frames eph measurements prns'.split()
CORE_ONLY = 'tx_sow az_rad el_rad iono_m tropo_m sigma_m'.split()
EPOCH_ALIAS = dict(rx_week='receiver_week', rx_sow='receiver_sow', n='n_sats', rms_m='residual_rms_m')
OBS_ALIAS = dict(cm='cm_locked', cl='cl_locked', type='message_type', frame_start='frame_start_sample',
                 code_week='tx_week', code_sow='tx_sow', jitter_cm_chips='jitter_chips')
EPOCH_MAP = {k: EPOCH_ALIAS.get(k, k) for k in EPOCHS if k not in AGGREGATES}
OBS_MAP = {k: OBS_ALIAS.get(k, k) for k in OBS if k != 'sample' and k not in CORE_ONLY}
TRACKING = 'cn0_dbhz doppler_hz ratio soft'.split()
ENU = 'east_mps north_mps up_mps'.split()
VELOCITY = 'vx_mps vy_mps vz_mps clock_drift_sps'.split()
POSITION = 'gps_week gps_sow x_m y_m z_m lat_deg lon_deg height_m clock_bias_s n prns rms_m gdop pdop hdop vdop'.split()
INTEGER = set('sample processed_samples frames rx_week gps_week n prn segment cl_phase type next_tow_s week code_week eph measurements'.split())
NUMBER = re.compile(r'-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?')


class Mismatch(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise Mismatch(message)


def read_csv(path):
    with path.open(encoding='utf-8', newline='') as f:
        return list(csv.reader(f, strict=True))


def table(rows, expected, count, name):
    require(rows and rows[0] == expected, f'{name}: unexpected header {rows[:1]!r}, expected {expected!r}')
    require(len(rows) == count + 1, f'{name}: expected {count} rows, got {len(rows)-1}')
    for line, row in enumerate(rows[1:], 2):
        require(len(row) == len(expected), f'{name}:{line}: wrong column count {len(row)}')


def number(raw, where):
    require(NUMBER.fullmatch(raw), f'{where}: expected a finite decimal, got {raw!r}')
    value = Decimal(raw)
    binary = float(raw)
    require(math.isfinite(binary) and (binary != 0 or not value), f'{where}: outside binary64 range')
    return value


def validate(row, where, gap=False):
    """Validate every nonblank core field, including diagnostics absent from Rune."""
    for k, raw in row.items():
        if gap and k in TRACKING:
            require(raw == 'NaN', f'{where} {k}: expected core loss sentinel')
            row[k] = ''
        elif k == 'status':
            require(raw in ('tracking', 'cnav', 'insufficient', 'rejected', 'fix'), f'{where}: bad status')
        elif k == 'prns' or raw == '':
            continue
        elif k == 'used' or (k in ('cm', 'cl') and 'prn' in row):
            require(raw in ('true', 'false'), f'{where} {k}: invalid boolean')
        elif k in INTEGER or k in ('cm', 'cl'):
            require(re.fullmatch(r'0|[1-9][0-9]*', raw), f'{where} {k}: invalid integer {raw!r}')
        else:
            number(raw, f'{where} {k}')


def presence(row, keys, present, where):
    for key in keys:
        require(bool(row[key]) == present, f'{where} {key}: unexpected presence or absence')


def compare(core, desktop, mapping, where, missing):
    for source, target in mapping.items():
        expected, actual = core[source], desktop[target]
        if not expected:
            missing[target] += 1
        if actual == expected:
            continue
        # Only numeric spellings may differ. Decimal prevents sub-ULP changes
        # from disappearing on conversion to a Python float.
        if (actual and expected and source not in INTEGER and source not in ('status', 'cm', 'cl', 'used')
                and number(actual, f'{where} {target}') == Decimal(expected)):
            continue
        raise Mismatch(f'{where} {target}: desktop {actual!r}, core {source} {expected!r}')


def derived(d, e, where):
    """These desktop-only fields are not counted as direct comparisons."""
    fix = e['status'] == 'fix'
    presence(d, ['tdop'], fix, where)
    if fix:
        g, p = float(e['gdop']), float(e['pdop'])
        require(g > p > 0, f'{where}: invalid GDOP/PDOP')
        tdop = math.sqrt(g*g - p*p)
        require(number(d['tdop'], where) == Decimal(str(tdop)), f'{where}: inconsistent TDOP')
    presence(d, ENU, bool(e['vx_mps']), where)
    if not e['vx_mps']:
        return
    # Only degree coordinates survive in the CSV. Converting back to radians
    # incurs rounding, so this independent rotation is a consistency check.
    lat, lon = (math.radians(float(e[k])) for k in ('lat_deg', 'lon_deg'))
    x, y, z = (float(e[k]) for k in VELOCITY[:3])
    s, c, sl, cl = math.sin(lat), math.cos(lat), math.sin(lon), math.cos(lon)
    expected = (-sl*x + cl*y, -s*cl*x - s*sl*y + c*z, c*cl*x + c*sl*y + s*z)
    bound = 16 * math.ulp(max(abs(x), abs(y), abs(z)))
    for k, value in zip(ENU, expected):
        require(abs(float(number(d[k], f'{where} {k}')) - value) <= bound, f'{where}: inconsistent {k}')


def check(desktop, epochs, obs, dropout=False, require_sigma=False):
    sigma = bool(desktop and desktop[0] == DESKTOP + ['sigma_m'])
    require(sigma or not require_sigma, 'desktop: required sigma_m column missing')
    header = DESKTOP + (['sigma_m'] if sigma else [])
    rows = COUNT * len(PRNS)
    table(desktop, header, rows, 'desktop')
    table(epochs, EPOCHS, COUNT, 'epochs')
    table(obs, OBS, rows, 'obs')
    mapping = dict(OBS_MAP)
    if sigma:
        mapping['sigma_m'] = 'sigma_m'
    direct = list(EPOCH_MAP.values()) + list(mapping.values())
    require(len(set(direct)) == len(direct) >= 47 and
            set(header) - set(direct) == {'signal', 'epoch', 'tdop', 'ephemeris', *ENU},
            'unmapped desktop columns')
    missing, statuses = Counter(), Counter()
    previous = gap_rows = sigma_rows = 0
    for index in range(1, COUNT + 1):
        e = dict(zip(EPOCHS, epochs[index]))
        sample = min(index * STEP, SAMPLES)
        where = f'epoch {index} sample {sample}'
        validate(e, where)
        require(e['sample'] == str(sample), f'{where}: unexpected core sample {e["sample"]}')
        processed = int(e['processed_samples'])
        require(max(previous, sample) <= processed <= SAMPLES, f'{where}: invalid processed_samples')
        previous = processed
        gap = dropout and 50 * RATE < sample <= 52 * RATE
        fix = e['status'] == 'fix'
        statuses[e['status']] += 1
        presence(e, POSITION, fix, where)
        presence(e, VELOCITY, bool(e['vx_mps']), where)
        presence(e, ['rx_week', 'rx_sow'], bool(e['rx_week']), where)
        require((fix and e['rx_week']) or (not fix and not e['vx_mps']), f'{where}: inconsistent times or velocity')
        require(not gap or e['status'] == 'tracking', f'{where}: stale solution during loss')
        counts, used = Counter(), []
        for offset, prn in enumerate(PRNS):
            i = (index - 1) * len(PRNS) + offset + 1
            d, o = dict(zip(header, desktop[i])), dict(zip(OBS, obs[i]))
            loc = f'{where} G{prn:02} row {i+1}'
            require(d['signal'] == 'GPS-L2C' and d['epoch'] == str(index), f'{loc}: wrong signal or epoch')
            require(o['sample'] == str(sample) and o['prn'] == str(prn), f'{loc}: wrong core key/order')
            validate(o, loc, gap)
            compare(e, d, EPOCH_MAP, loc, missing)
            compare(o, d, mapping, loc, missing)
            presence(o, ['symbol_sample', 'segment', 'cm', 'cl', 'frames', 'used'], True, loc)
            cm, cl, selected = (o[k] == 'true' for k in ('cm', 'cl', 'used'))
            require(cm != gap and (not cl or cm), f'{loc}: unexpected lock state')
            presence(o, TRACKING, cm, loc)
            presence(o, ['cl_phase'], cl, loc)
            require(not cl or int(o['cl_phase']) < 75, f'{loc}: CL phase outside 0..74')
            presence(o, ['type'], int(o['frames']) > 0, loc)
            presence(o, ['frame_start', 'next_tow_s'], bool(o['frame_start']), loc)
            presence(o, ['code_week', 'code_sow'], bool(o['code_week']), loc)
            if gap:
                gap_rows += 1
                presence(o, ['frame_start', 'week', 'toe_s', 'code_week', 'pseudorange_m'], False, loc)
            eph, measured = bool(o['toe_s']), bool(o['pseudorange_m'])
            require(d['ephemeris'] == str(eph).lower(), f'{loc}: ephemeris differs from core TOE availability')
            presence(o, ['tx_sow', 'jitter_cm_chips'], measured, loc)
            require(not measured or (cm and eph and o['code_week'] and o['week']), f'{loc}: measurement without time or ephemeris')
            presence(o, ['residual_m', 'az_rad', 'el_rad', 'iono_m', 'tropo_m', 'sigma_m'], selected, loc)
            presence(o, ['residual_mps'], selected and bool(e['vx_mps']), loc)
            if selected:
                require(measured and fix and Decimal(o['sigma_m']) > 0, f'{loc}: invalid used observation or sigma')
                sigma_rows += 1
                used.append(str(prn))
            counts.update(cm=cm, cl=cl, frames=int(o['frames']), eph=eph, measurements=measured)
            if offset == 0:
                first = d
                derived(d, e, loc)
            else:
                for k in ['tdop', *ENU]:
                    require(d[k] == first[k], f'{loc}: repeated {k} differs')
        require(not fix or len(used) >= 4, f'{where}: fewer than four used PRNs')
        require(e['n'] == (str(len(used)) if fix else '') and e['prns'] == ' '.join(used),
                f'{where}: inconsistent used PRNs')
        for key, value in counts.items():
            require(e[key] == str(value), f'{where}: inconsistent {key} aggregate')
    require(statuses['fix'] and sigma_rows, 'no solved epochs or used observations')
    return dict(epochs=COUNT, rows=rows, statuses=dict(statuses), dropout_rows=gap_rows,
                exact_fields=len(direct), fields=direct, comparisons=len(direct)*rows,
                missing_cells=sum(missing.values()), missing_by_field=dict(missing),
                core_sigma_values=sigma_rows, sigma_compared=sigma,
                core_only=[k for k in CORE_ONLY if k not in mapping],
                derived=['ephemeris from toe_s', 'tdop from gdop/pdop', 'ENU rotation within 16 velocity ULPs'])


def changed(rows, i, key, value):
    copy = rows.copy()
    copy[i] = rows[i].copy()
    copy[i][rows[0].index(key)] = value
    return copy


def self_test(d, e, o, dropout):
    """Mutate only in-memory copies of an already accepted input triple."""
    rejected = []

    def reject(name, desktop=d, epochs=e, obs=o, strict=False):
        try:
            check(desktop, epochs, obs, dropout, strict)
        except Mismatch:
            rejected.append(name)
        else:
            raise Mismatch(f'negative test accepted: {name}')

    reject('empty input', [], [], [])
    reject('headers only', d[:1], e[:1], o[:1])
    reject('duplicate header', changed(d, 0, 'ratio', 'soft'))
    reject('extra header', epochs=[e[0]+['unexpected'], *e[1:]])
    reject('missing column', obs=[o[0][:-1], *o[1:]])
    reject('extra cell', [d[0], d[1]+[''], *d[2:]])
    reject('short row', obs=[o[0], o[1][:-1], *o[2:]])
    reject('reordered desktop', [d[0], d[2], d[1], *d[3:]])
    reject('duplicate key on both sides', [d[0], d[1], *d[1:-1]], obs=[o[0], o[1], *o[1:-1]])
    reject('duplicate epoch', epochs=[e[0], e[1], *e[1:-1]])
    reject('skipped epoch', epochs=changed(e, 2, 'sample', str(3*STEP)))
    reject('coordinated truncation', d[:-len(PRNS)], e[:-1], o[:-len(PRNS)])
    reject('extra observation', obs=o + [o[-1]])
    reject('wrong signal', changed(d, 1, 'signal', 'GPS-L2CM'))
    reject('wrong epoch counter', changed(d, 2, 'epoch', '2'))
    reject('wrong observation sample', obs=changed(o, 2, 'sample', str(2*STEP)))
    reject('core aggregate', epochs=changed(e, 1, 'frames', '99'))
    reject('core nonfinite', obs=changed(o, 1, 'cn0_dbhz', 'NaN'))
    reject('desktop infinity', changed(d, 1, 'doppler_hz', 'inf'))
    reject('blank replaced by zero', changed(d, 1, 'residual_m', '0'))
    reject('fake missing on both sides', changed(d, 1, 'cn0_dbhz', ''), obs=changed(o, 1, 'cn0_dbhz', ''))
    reject('missing sentinel outside gap', changed(d, 1, 'soft', ''), obs=changed(o, 1, 'soft', 'NaN'))
    reject('numeric change below float resolution', changed(d, 1, 'cn0_dbhz',
           str(Decimal(d[1][d[0].index('cn0_dbhz')]) + Decimal('1e-23'))))
    i = next(i for i, row in enumerate(o[1:], 1) if row[o[0].index('used')] == 'true')
    reject('wrong time mapping', changed(d, i, 'tx_sow', o[i][o[0].index('tx_sow')]))
    reject('missing solution', changed(d, i, 'x_m', ''))
    reject('changed residual', changed(d, i, 'residual_m', '123456'))
    reject('unreported core diagnostic infinity', obs=changed(o, i, 'az_rad', 'Infinity'))
    reject('invalid sigma', obs=changed(o, i, 'sigma_m', '-1'))
    reject('missing sigma', obs=changed(o, i, 'sigma_m', ''))
    reject('changed TDOP', changed(d, i, 'tdop', '999'))
    reject('changed ENU', changed(d, i, 'north_mps', '999'))
    if dropout:
        j = 250 * len(PRNS) + 1
        reject('stale tracking during loss', changed(d, j, 'doppler_hz', '0'))
        reject('noncanonical gap sentinel', obs=changed(o, j, 'ratio', 'nan'))
        reject('blank core loss sentinel', obs=changed(o, j, 'soft', ''))
        reject('desktop NaN during loss', changed(d, j, 'cn0_dbhz', 'NaN'))
    if 'sigma_m' not in d[0]:
        reject('required desktop sigma absent', strict=True)
        # Exercise the extended schema without claiming a real desktop export.
        column = o[0].index('sigma_m')
        d = [row + [ob[column]] for row, ob in zip(d, o)]
        check(d, e, o, dropout, True)
    reject('changed exported sigma', changed(d, i, 'sigma_m', '123456'), strict=True)
    reject('missing exported sigma', changed(d, i, 'sigma_m', ''), strict=True)
    return rejected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('desktop', 'epochs', 'obs'):
        parser.add_argument('--' + name, required=True, type=Path)
    parser.add_argument('--dropout', action='store_true', help='Expect loss at 50 < t <= 52 seconds')
    parser.add_argument('--require-sigma', action='store_true', help='Require sigma_m appended to the desktop header')
    parser.add_argument('--self-test', action='store_true', help='Run in-memory negative tests after comparison')
    args = parser.parse_args()
    paths = {k: str(getattr(args, k)) for k in ('desktop', 'epochs', 'obs')}
    try:
        inputs = [read_csv(Path(path)) for path in paths.values()]
        report = check(*inputs, args.dropout, args.require_sigma)
        if args.self_test:
            report['negative_tests_rejected'] = self_test(*inputs, args.dropout)
        if not report['sigma_compared']:
            print('Legacy desktop CSV lacks sigma_m. Only core sigma presence, finiteness and positivity checked.', file=sys.stderr)
        print(json.dumps(dict(passed=True, inputs=paths, **report), indent=2, allow_nan=False))
    except (OSError, csv.Error, ValueError, InvalidOperation, OverflowError) as error:
        print(json.dumps(dict(passed=False, inputs=paths, error=str(error)), indent=2))
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
