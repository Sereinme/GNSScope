"""Compare L1C IQ runs with independent fields, transmission times and motion."""
import argparse
import csv
import math
from pathlib import Path
from statistics import median
import subprocess

import qa_common as qa
from qa_common import require


def replay(binary, iq, out, fs, offset, prns, limit):
    for mode, order, chunk in [('parallel', prns, 131072), ('serial', prns[::-1], 65537)]:
        cmd = [binary, iq, out/mode, fs, offset, ','.join(map(str, order)), mode, chunk, limit]
        subprocess.run(list(map(str, cmd)), check=True)

    def read(name):
        path = out/'parallel'/name
        require(path.read_bytes() == (out/'serial'/name).read_bytes(), f'Chunk-dependent {name}')
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        require(all(None not in r and None not in r.values() for r in rows), name)
        return rows

    frames, epochs, obs = map(read, ('frames.csv', 'epochs.csv', 'observations.csv'))
    n = iq.stat().st_size // 2
    require([int(e['sample']) for e in epochs] == [*range(fs//5, n, fs//5), n], 'Epochs and short tail')
    sats = [f'G{i:02}' for i in sorted(prns)]
    require(len(obs) == len(epochs)*len(sats), 'Observation count')
    for i, e in enumerate(epochs):
        rows = obs[i*len(sats):(i+1)*len(sats)]
        require([r['satellite'] for r in rows] == sats and all(r['sample'] == e['sample'] for r in rows), i)
        require(sum(r['used'] == 'true' for r in rows) == int(e['used']) and
                sum(bool(r['pseudorange_m']) for r in rows) == int(e['available']), i)
        require(bool(e['gps_sow']) == bool(e['x_m']) == (int(e['used']) >= 4), i)
        for r in rows:
            require(bool(r['pseudorange_m']) == (r['status'] == 'Available'), r)
            if not r['pseudorange_m']:
                require(r['used'] == 'false' and not any(r[k] for k in
                        ('tx_sow', 'x_m', 'component', 'clock_s', 'doppler_hz')), r)
                continue
            require(r['unhealthy'] == 'false' and r['data_state'] == 'Locked', r)
            require(any(f['satellite'] == r['satellite'] and f['segment'] == r['data_segment'] and
                        int(f['decision_sample_exclusive']) <= int(e['sample']) for f in frames), r)
            dt = (int(e['receiver_week']) - int(r['tx_week'])) * 604800
            dt += float(e['receiver_sow']) - float(r['tx_sow']) - float(r['clock_s'])
            require(abs(dt*299792458 - float(r['pseudorange_m'])) < .05, 'Code and clock closure')
    return frames, epochs, obs


def no_nav(binary, iq, out):
    require(qa.digest(iq) == '62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b' and
            qa.digest(iq.with_suffix('.ini')) == '3c7aca220ed190b73201f1f75ce216f787fb9fbbd096d4e8d5078cb30040a7c8',
            'Expected pinned LabSat L1 input and INI')
    frames, epochs, obs = replay(binary, iq, out, 10230000, 0, [28], 1500)
    require(not frames and all(not e['receiver_sow'] and not e['gps_sow'] for e in epochs), 'False GNSS time')
    require(all(r['data_state'] == r['pilot_state'] == 'Locked' and r['status'] == 'AwaitingFrame'
                and not r['unhealthy'] for r in obs), 'Expected tracking only')
    synced = sum(bool(r['overlay']) for r in obs)
    require(synced > 530, 'L1CO synchronization lost')
    return dict(case='sky', epochs=len(epochs), overlay_epochs=synced, frames=0, fixes=0)


def xyz(row):
    return [float(row[k]) for k in ('x_m', 'y_m', 'z_m')]


def verify(data, frames, epochs, obs):
    import l1c_simulation as sim
    ref, scene = sim.ref, sim.scene
    fixes = [e for e in epochs if e['x_m']]
    require(len(frames) == len(data) and len(fixes) == 18, 'Frame or fix count')
    require(all(e['used'] == e['available'] == '6' and int(e['gps_week']) == scene.WEEK for e in fixes),
            'Fix qualification')
    errors, speed, time = [], [], []
    for e in fixes:
        t = float(e['elapsed_s'])
        rx, v = scene.trajectory(t)
        errors.append(math.dist(xyz(e), rx))
        speed.append(math.dist([float(e[k]) for k in ('ve_mps', 'vn_mps', 'vu_mps')],
                               ref.enu(*ref.geodetic(rx)[:2]) @ v))
        time.append(abs(float(e['gps_sow']) - (scene.T0+t)))
    stats = {}
    for prn, eph in data.items():
        sat = f'G{prn:02}'
        f, = [r for r in frames if r['satellite'] == sat]
        fields = dict(toi=(sim.START//18+1) % 400, itow=sim.START//7200, week=scene.WEEK,
                      start_sow=sim.START, page=1, toe_s=eph['toe_s'], top_s=eph['top_s'], wn_op=eph['wnop8'],
                      ura_ed=eph['ura_ed'], ura_ned0=eph['ura_ned0'], sf1_errors=1, sf2_errors=5, sf3_errors=3)
        require(all(int(f[k]) == n for k, n in fields.items()), (sat, f))
        require(float(f['tgd_s']) == eph['tgd_s'] and f['continuous_time'] == 'true' and
                (f['unhealthy'] == 'true') == (prn == 10), f)
        for name, pilot in [('isc_l1cp_s', True), ('isc_l1cd_s', False)]:
            missing = prn == 32 or (prn == 3 and pilot)
            require(not f[name] if missing else float(f[name]) == sim.bias(prn, pilot), f)
        rows = [r for r in obs if r['satellite'] == sat]
        used = sum(r['used'] == 'true' for r in rows)
        if prn in sim.PRN_ERRORS:
            reason = sim.PRN_ERRORS[prn]
            require(not any(r['pseudorange_m'] for r in rows) and all(r['status'] == reason for r in rows[-18:]), sat)
            stats[sat] = dict(used=used, rejected=reason)
            continue
        require(used == len(fixes), sat)
        ranges, frequencies, positions, clocks = [], [], [], []
        for r, e in zip(rows, epochs):
            if not r['pseudorange_m']:
                continue
            pilot = prn != 3
            require(r['component'] == ('GPS-L1CP' if pilot else 'GPS-L1CD') and r['overlay'] and
                    r['pilot_state'] == 'Locked', r)
            t = float(e['elapsed_s'])
            cd, cp, phase = sim.propagation(prn, eph, t)
            delay = cp if pilot else cd
            previous = sim.propagation(prn, eph, t-.2)[2]
            expected = ref.C * (delay + (float(e['receiver_sow']) - (scene.T0+t)))
            ranges.append(abs(expected - float(r['pseudorange_m'])))
            frequencies.append(abs((phase-previous)/.2 - float(r['doppler_hz'])))
            tx = float(r['tx_sow'])
            sv, rel = ref.orbit(eph, tx)
            dt = ref.wrap(tx-eph['toc_s'])
            clock = eph['af0_s'] + dt*(eph['af1'] + dt*eph['af2']) + rel - eph['tgd_s'] + sim.bias(prn, pilot)
            positions.append(math.dist(xyz(r), sv))
            clocks.append(abs(clock-float(r['clock_s'])))
        stats[sat] = dict(used=used, component='L1CD' if prn == 3 else 'L1CP',
                          max_range_error_m=max(ranges), max_doppler_error_hz=max(frequencies),
                          max_sat_position_error_m=max(positions), max_sat_clock_error_s=max(clocks))
        require(max(positions) < .001 and max(clocks) < 1e-12, (sat, stats[sat]))
        require(max(ranges) < .5 and max(frequencies) < .3, (sat, stats[sat]))
    require(max(errors) < 1 and max(speed) < .15 and max(time) < 3e-9, (max(errors), max(speed), max(time)))
    return dict(case='motion', epochs=len(epochs), frames=len(frames), fixes=len(fixes), satellites=stats,
                first_fix_s=float(fixes[0]['elapsed_s']), max_position_error_m=max(errors), median_error_m=median(errors),
                max_velocity_error_mps=max(speed), max_clock_error_s=max(time))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument('--sky', type=Path)
    mode.add_argument('--skydel', type=Path)
    p.add_argument('--reference', type=Path)
    p.add_argument('--ldpc', type=Path)
    args = p.parse_args()
    out = qa.fresh_directory(args.out)
    if args.sky:
        iq = args.sky
        result = no_nav(args.binary, iq, out)
    elif args.skydel:
        import l1c_skydel as fgi
        iq, reference = fgi.load(args.skydel)
        result = fgi.verify(reference, *replay(args.binary, iq, out, fgi.FS, 0, fgi.PRNS, 5000))
        result['csv_sha256'] = {p.name: qa.digest(p) for p in (out/'parallel').glob('*.csv')}
    else:
        import l1c_simulation as sim
        iq = out/'l1c.iq'
        data = sim.constellation(args.reference)
        require(sim.gen_cnav2_ldpc.generate(args.ldpc) == sim.gen_cnav2_ldpc.OUTPUT.read_text(), 'LDPC tables')
        sim.simulate(args.ldpc, data, iq)
        result = verify(data, *replay(args.binary, iq, out, sim.FS, sim.IF, sim.PRNS, 4500))
    qa.save(out/'summary.json', dict(passed=True, iq_sha256=qa.digest(iq), identical_csv=3, **result))


if __name__ == '__main__':
    main()
