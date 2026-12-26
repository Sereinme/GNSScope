"""Synthetic negative controls for the external L1C comparison."""
import unittest
from unittest.mock import patch

import numpy as np

import l1c_skydel as fgi
from l1c_simulation import bits, crc


class SkydelTests(unittest.TestCase):
    def test_reference_requires_both_headers_both_crcs_and_sender(self):
        # Pack a small systematic test vector without needing a MAT file.
        sf2 = crc(bits(2281, 13) + bits(59, 8) + bits(1440, 11) + '0'*544)
        sf3 = crc(bits(4, 8) + bits(2, 6) + '0'*236)
        coded = np.array(list(sf2+'0'*600+sf3+'0'*274), dtype=int)
        symbols = np.concatenate([fgi.header(268), coded.reshape(38, 46).T.ravel(), fgi.header(269)])
        fields = fgi.frame(symbols, 4, 268)
        self.assertEqual((fields['week'], fields['start_sow'], fields['top_s'], fields['page']),
                         (2281, 429606, 432000, 2))
        for index in (0, 52, 52+1200//46+38*(1200 % 46), 1851):
            corrupt = symbols.copy()
            corrupt[index] ^= 1
            with self.subTest(index=index), self.assertRaises(ValueError):
                fgi.frame(corrupt, 4, 268)
        with self.assertRaises(ValueError):
            fgi.frame(symbols, 5, 268)

    def test_frame_comparison_rejects_bias_time_health_and_boundary_changes(self):
        fields = dict(toi=268, unhealthy=False, isc_l1cp_s=0., top_s=432000, wn_op=233)
        ref = dict(frames={268: (fields, 100.5, 463000100.5)})
        row = dict({k: str(v).lower() for k, v in fields.items()}, continuous_time='true', segment='0',
                   start_sample='101', decision_sample_exclusive='463000101')
        self.assertEqual(fgi.check_frame(row, ref), (.5, .5))
        for key, value in dict(unhealthy='true', isc_l1cp_s='1e-10', wn_op='232', top_s='429300',
                               start_sample='104', decision_sample_exclusive='463000090', toi='269',
                               continuous_time='false', segment='1').items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                fgi.check_frame(dict(row, **{key: value}), ref)

    def test_decoded_future_reference_is_healthy_but_not_usable(self):
        row = dict.fromkeys('component pseudorange_m tx_week tx_sow x_m y_m z_m clock_s doppler_hz'.split(), '')
        row.update(data_state='Locked', status='TimeMismatch', unhealthy='false', used='false')
        fgi.check_rejection(row, True)
        fgi.check_rejection(dict(row, data_state='Weak', status='NoLock'), True)
        fgi.check_rejection(dict(row, status='AwaitingFrame', unhealthy=''), False)
        for key, value in dict(tx_week='2281', pseudorange_m='0', status='Available', unhealthy='true',
                               component='GPS-L1CP', used='true', data_state='Weak').items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                fgi.check_rejection(dict(row, **{key: value}), True)

    def test_common_clock_overlay_and_last_second_are_distinct(self):
        ref = dict(samples=np.array([4500000., 4750000.]), freq=np.array([180., 180.]), first=3)
        row = dict(sample='5000000', pilot_segment='0', pilot_state='Locked', pilot_cn0='38',
                   pilot_origin='4750000', pilot_hz='180', overlay='1799')
        self.assertEqual(fgi.check_track(row, ref, 'pilot'), (0., 0.))
        for key, value in dict(overlay='0', pilot_origin='4749998', pilot_hz='nan', pilot_segment='1',
                               pilot_state='Weak', pilot_cn0='').items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                fgi.check_track(dict(row, **{key: value}), ref, 'pilot')
        tail = dict(row, sample='3000000000', pilot_origin='2999750000')
        self.assertIsNone(fgi.check_track(tail, ref, 'pilot'))
        for change in (dict(pilot_origin='4750000'), dict(overlay='-1'), dict(overlay='3599')):
            with self.subTest(change=change), self.assertRaises(ValueError):
                fgi.check_track(dict(tail, **change), ref, 'pilot')

    def test_bad_digest_never_reaches_mat_reader(self):
        from pathlib import Path
        import tempfile
        with tempfile.TemporaryDirectory() as tmp, patch.object(fgi, 'loadmat') as parse, \
                patch.object(fgi, 'FGI_L1C', {'recording.iq': (2, 'invalid')}):
            (Path(tmp)/'recording.iq').write_bytes(b'iq')
            with self.assertRaises(ValueError):
                fgi.load(Path(tmp))
            parse.assert_not_called()
