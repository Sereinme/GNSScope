"""Small offline checks for the L5 audit. No desktop binary or IQ files required."""
import csv
import json
import tempfile
import unittest
from collections import defaultdict
from pathlib import Path

import l5_accuracy as a


def page(prn, healthy=True, l1=True):
    # MT10 with a valid CRC, ending at GPS SOW 6.
    payload = f'10001011{prn:06b}{10:06b}{1:017b}0{2450:013b}{int(not l1)}0{int(not healthy)}'.ljust(276, '0')
    crc = 0
    for bit in payload:
        feedback = (crc >> 23) ^ int(bit)
        crc = ((crc << 1) & 0xffffff) ^ (0x864cfb if feedback else 0)
    return dict(prn=prn, type=10, bits=payload+f'{crc:024b}', next_tow_s=6,
                published=31*a.STEP, start=2_000_000.)


def write(path, rows):
    with path.open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(dict.fromkeys(k for r in rows for k in r)))
        writer.writeheader()
        writer.writerows(rows)


class L5AccuracyTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)/'desktop'
        (self.root/'l5').mkdir(parents=True)
        self.frames = {prn: [page(prn)] for prn in range(1, 5)}
        self.rows = [dict(signal='GPS-L5', sample=i*a.STEP, epoch=i, status='tracking', range_status='no_lock')
                     for i in range(1, 31)]
        self.rows.extend(dict(signal='GPS-L5', sample=31*a.STEP, epoch=31, status='fix', prn=prn,
                              frames=1, message_type=10, next_tow_s=6, frame_start_sample=2_000_000,
                              segment=0, range_status='available', q5_locked='true', l5_healthy='true',
                              ephemeris='true', used='true', cn0_dbhz=38, q5_coherence=.9, doppler_hz=-111,
                              receiver_week=2450, receiver_sow=6.21, code_week=2450, code_sow=6.13,
                              pseudorange_m=.08*a.C, residual_m=0, residual_mps=0, n_sats=4,
                              gps_week=2450, gps_sow=6.2, x_m=6378137, y_m=3, z_m=4,
                              vx_mps=0, vy_mps=0, vz_mps=1) for prn in self.frames)
        self.truth = self.root/'truth.csv'
        self.obs = self.root/'observables.csv'
        write(self.truth, [dict(sample=i*a.STEP, week=2450, sow=i/5, x=6378137, y=0, z=0,
                                vx=0, vy=0, vz=0) for i in range(1, 32)])
        self.expected = [dict(sample=31*a.STEP, prn=prn, health='true', ephemeris='true',
                              qualified='true', used='true', code_week=2450, code_sow=6.13,
                              pseudorange_m=.07*a.C, doppler_hz=-110) for prn in self.frames]

    def run_audit(self, reference=True, policy='strict'):
        (self.root/'frames.json').write_text(json.dumps(self.frames))
        write(self.root/'l5/epochs.csv', self.rows)
        write(self.obs, self.expected)
        return a.audit(self.root, self.truth, self.obs) if reference else a.audit(self.root, policy=policy)

    def test_clock_and_contributions(self):
        r = self.run_audit()
        self.assertEqual(r['first_fix_s'], 6.2)
        self.assertEqual((r['fix_fraction'], r['eligible_fix_fraction']), (1/31, 1))
        self.assertEqual(r['per_prn']['G04']['counts']['velocity_used'], 1)
        self.assertLess(r['errors']['range_m']['max_abs'], 1e-5)
        for field, rms in [('time_ns', 0), ('position_m', 5), ('velocity_mps', 1), ('doppler_hz', 1)]:
            self.assertEqual(r['errors'][field]['rms'], rms)
        self.assertEqual(self.run_audit(False)['errors'], {})

    def test_week_boundary(self):
        self.assertAlmostEqual(a.elapsed((2450, .04), (2449, 604799.96)), .08)
        for bad in [(2450, 604800), (-1, 0), (2450, 'NaN')]:
            with self.assertRaises(ValueError):
                a.elapsed(bad, (2450, 0))

    def test_elapsed_reference_skips_tail_and_removes_only_common_offset(self):
        self.rows.extend(dict(row, sample=32*a.STEP, epoch=32) for row in self.rows[-4:])
        self.run_audit(False)
        write(self.truth, [dict(elapsed_s=6.2, ecef_x_m=6378137, ecef_y_m=0, ecef_z_m=0,
                                ecef_vx_mps=0, ecef_vy_mps=0, ecef_vz_mps=1)])
        observations = []
        for prn in self.frames:
            delay = .07 + (1e-9 if prn == 1 else 0)
            observations.append(dict(elapsed_s=6.2, prn=prn, signal_delay_s=delay,
                                     expected_pseudorange_m=delay*a.C, expected_doppler_hz=-111))
        write(self.obs, observations)
        r = a.audit(self.root, self.truth, self.obs, elapsed_only=True)
        self.assertEqual(r['reference'], 'elapsed_only')
        self.assertNotIn('time_ns', r['errors'])
        self.assertEqual(r['counts']['missing_fix_truth'], 1)
        self.assertEqual(r['counts']['missing_channel_truth'], 4)
        self.assertEqual(r['errors']['position_m']['n'], 1)
        self.assertAlmostEqual(r['errors']['relative_code_ns']['max_abs'], 1)
        self.assertAlmostEqual(r['errors']['relative_range_m']['max_abs'], a.C*1e-9)
        observations[0]['expected_pseudorange_m'] = 1
        write(self.obs, observations)
        with self.assertRaisesRegex(ValueError, 'propagation'):
            a.audit(self.root, self.truth, self.obs, elapsed_only=True)

    def test_input_extent_and_velocity_contributors(self):
        self.rows[-1]['residual_mps'] = ''
        with self.assertRaisesRegex(ValueError, 'velocity contributors'):
            self.run_audit(False)
        self.rows[-1]['residual_mps'] = '0'
        (self.root.parent/'summary.json').write_text(json.dumps({'inputs': {'l5': {'bytes': 64*a.STEP}}}))
        with self.assertRaisesRegex(ValueError, 'truncated'):
            self.run_audit(False)

    def test_unhealthy_and_bad_crc(self):
        self.frames[1] = [page(1, False)]
        with self.assertRaisesRegex(ValueError, 'health'):
            self.run_audit(False)
        self.frames[1][0]['bits'] = self.frames[1][0]['bits'][:-1] + str(1-int(self.frames[1][0]['bits'][-1]))
        with self.assertRaisesRegex(ValueError, 'CRC'):
            self.run_audit(False)

    def test_quality_and_pvt_flags(self):
        r = self.rows[-1]
        for key, bad in [('q5_coherence', .2), ('cn0_dbhz', 24), ('n_sats', 3), ('used', 'false'),
                         ('pseudorange_m', 100), ('range_status', 'quality_or_time'), ('doppler_hz', 'inf'),
                         ('prn', 3), ('vx_mps', ''), ('frames', 2), ('residual_m', '')]:
            old, r[key] = r[key], bad
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.run_audit(False)
            r[key] = old

    def test_opt_in_and_broadcast_flags_are_independent(self):
        for row in self.rows:
            row.update(l5_health_policy='l1_reference', research_only='true')
            if row.get('prn'):
                self.frames[row['prn']] = [page(row['prn'], False)]
                row.update(l5_healthy='false', l1_healthy='true')
        self.assertTrue(self.run_audit(False, 'l1_reference')['research_only'])
        with self.assertRaisesRegex(ValueError, 'health policy'):
            self.run_audit(False)
        self.frames[4] = [page(4, False, False)]
        with self.assertRaisesRegex(ValueError, 'L1 health'):
            self.run_audit(False, 'l1_reference')
        self.rows[-1]['l1_healthy'] = 'false'
        with self.assertRaisesRegex(ValueError, 'inconsistent ranging'):
            self.run_audit(False, 'l1_reference')
        for r in self.rows:
            r['l5_health_policy'] = 'research'
        self.assertEqual(self.run_audit(False, 'research')['counts']['used'], 4)
        self.rows[0]['research_only'] = 'false'
        with self.assertRaisesRegex(ValueError, 'health policy'):
            self.run_audit(False, 'research')

    def test_unused_qualified_and_unhealthy(self):
        r = dict(self.rows[-1], used='false', residual_m='', residual_mps='')
        self.assertEqual(a.channel(r, 'true', None, None, defaultdict(list)), (True, False))
        r.update(ephemeris='false', l5_healthy='false', range_status='unhealthy_mt10', pseudorange_m='')
        self.assertEqual(a.channel(r, 'false', None, None, defaultdict(list)), (False, False))
        r.update(used='true', residual_m=1)
        with self.assertRaises(ValueError):
            a.channel(r, 'false', None, None, defaultdict(list))

    def test_reference_scope_and_missing_epochs(self):
        self.expected[-1]['qualified'] = 'false'
        with self.assertRaisesRegex(ValueError, 'flag mismatch'):
            self.run_audit()
        self.expected.pop()
        with self.assertRaisesRegex(ValueError, 'missing reference channel'):
            self.run_audit()
        self.expected.append(self.expected[0])
        with self.assertRaisesRegex(ValueError, 'duplicate reference'):
            self.run_audit()
        self.rows.pop(1)
        with self.assertRaisesRegex(ValueError, 'schedule'):
            self.run_audit(False)


if __name__ == '__main__':
    unittest.main(verbosity=2)
