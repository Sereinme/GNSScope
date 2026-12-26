"""Offline tests for the TEX-CUP excerpt. Requires NumPy and SciPy, no RF files."""
import struct
import tempfile
import unittest
from pathlib import Path

import numpy as np

import l2c_texcup as t


class TexcupTests(unittest.TestCase):
    def test_sign_magnitude_and_byte_stride(self):
        # Channel 1 in the bitpacking PDF, from the May 12 rover prefix.
        raw = np.frombuffer(bytes.fromhex('080016510c8760c252c6de893a9ad8f1'), np.uint8)
        expected = [-1, 1, -1, 3, 1, 1, -3, -1, 3, -1, -1, -3, 1, 1, 1, 3]
        np.testing.assert_array_equal(t.unpack(np.roll(raw, -2), 1), expected)
        np.testing.assert_array_equal(t.unpack(raw, 0)[:4], [-3, -1, -1, -1])
        with self.assertRaises(ValueError):
            t.unpack(raw[:-1], 1)

    def test_fir_overlap_and_carrier_phase(self):
        raw = np.random.default_rng(33).integers(256, size=17000, dtype=np.uint8)
        for lane in (0, 1):
            whole = np.concatenate(list(t.baseband(raw, lane, 17000)))
            self.assertEqual((whole.size, whole.dtype), (2*17*1023, np.int8))
            for chunk in (1000, 4000, 9000):
                np.testing.assert_array_equal(whole, np.concatenate(list(t.baseband(raw, lane, chunk))))
        with self.assertRaises(ValueError):
            list(t.baseband(raw, 0, 999))

    def test_coordinates_and_utc(self):
        self.assertEqual((t.WEEK, t.SOW), (2052, 410538))
        xyz, v = t.ecef(0, 0, 3, 1, 2, -3)
        np.testing.assert_array_equal(xyz, [6378140, 0, 0])
        np.testing.assert_array_equal(v, [-3, 2, 1])
        _, v = t.ecef(0, 90, 0, 1, 2, -3)
        np.testing.assert_allclose(v, [-2, -3, 1])

    def test_pvt_geodetic_limits(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d)/'sbf'
            block = struct.pack('<2sHHHIHBB28xfff', b'$@', 0, 4007, 56, t.SOW*1000, t.WEEK, 6, 0, 1, 2, -3)
            f.write_bytes(block + struct.pack('<2sHHH44x', b'$@', 0, 4017, 60))
            np.testing.assert_array_equal(t.sbf_velocities(f)[0], [1, 2, -3])
            for bad in (block[:-4], block+block, block+b'$@'):
                f.write_bytes(bad)
                with self.assertRaises(ValueError):
                    t.sbf_velocities(f)

    def test_phase_gap_and_common_pairs(self):
        x, y = np.array([1, 1.02, 2]), np.array([0, 2, 3])
        self.assertAlmostEqual(t.interpolate(x, y, 1.01, .021), 1)
        self.assertEqual(t.interpolate(x, y, 2, .021), 3)
        for time in (0, 1.1, 2.1):
            self.assertIsNone(t.interpolate(x, y, time, .021))
        result = t.differences([{(1, 1): 3, (1, 2): 9, (1, 3): 90}, {(1, 1): 5, (1, 2): 5}], range(2))
        self.assertEqual(result, [dict(pairs=1, rms_cycles=6), dict(pairs=1, rms_cycles=0)])

    def test_cm_confirmation_uses_the_third_window_end(self):
        step, period = t.FS // 5, t.FS // 50
        symbols = [dict(prn=n, segment=0, sample=step - i*period + offset, locked='true')
                   for i in (3, 2, 1) for n, offset in [(4, .49), (8, .5)]]
        # PRN 4 restarts just in time to finish a single new symbol by epoch 2.
        symbols.extend(dict(prn=4, segment=1, sample=2*step + i*period, locked='true')
                       for i in (-1, 0, 1))
        expected, pending = t.cm_publications(symbols, 3)
        self.assertEqual(pending, {(step, 8): 1, (2*step, 4): 2*period})
        self.assertEqual(expected[step, 4], (0, step - period + .49))
        self.assertEqual(expected[3*step, 4], (1, 2*step + period))
        self.assertEqual(expected[3*step, 8], expected[2*step, 8])
        with self.assertRaises(ValueError):
            t.cm_publications(symbols[:-1], 3)
        with self.assertRaises(ValueError):
            t.cm_publications(symbols + [symbols[-1]], 3)

    def test_reject_early_duplicate_truncated_or_stale_observations(self):
        step = t.FS // 5
        expected = {(step, 4): (0, 11.), (2*step, 4): (1, 12.)}
        a = dict(sample=step, prn=4, segment=0, symbol_sample=11.)
        b = dict(sample=2*step, prn=4, segment=1, symbol_sample=12.)
        t.check_publications([a, b], expected)
        for rows in ([a, dict(a, prn=8), b], [a, a, b], [b, a], [a],
                     [a, dict(b, segment=0)], [a, dict(b, symbol_sample=11.)]):
            with self.assertRaises(ValueError):
                t.check_publications(rows, expected)


if __name__ == '__main__':
    unittest.main(verbosity=2)
