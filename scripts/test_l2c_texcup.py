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


if __name__ == '__main__':
    unittest.main(verbosity=2)
