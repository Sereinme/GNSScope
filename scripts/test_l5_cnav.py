"""Offline RINEX and L5 frame checks, with no network access or IQ fixtures."""
import gzip
import json
import tempfile
import unittest
from pathlib import Path

import l5_cnav as cnav


HEADER = ('     4.02           NAVIGATION DATA     M                   RINEX VERSION / TYPE\n'
          + ' '*60 + 'END OF HEADER\n')


def record(prn=3, health=1, week=2435):
    sv = f'G{prn:02d}'
    rows = [[0, 0, 0], [0, -1, 0, 0], [0, .001953125, 0, 5153.611355156692],
            [0, 0, 0, 0], [0, 0, 0, -8.168140899333462e-9], [0, 0, -2, 0],
            [-1, health, -2**-35, 0], [0, 0, 0, 3*2**-35], [6, week]]
    data = f'> EPH {sv} CNAV\n{sv} 2026 09 06 00 00 00'
    for i, row in enumerate(rows):
        data += ('    ' if i else '') + ''.join(f'{v:19.12E}' for v in row) + '\n'
    return data


def page(kind, next_sow, changes=()):
    payload = list(f'10001011000011{kind:06b}{next_sow//6:017b}'.ljust(276, '0'))
    fields = {10: [(39, 13, 2435), (54, 1, 1), (66, 5, -1), (206, 33, 1 << 25)],
              11: [(180, 24, -256)], 30: [(50, 5, -2), (128, 13, -1), (180, 13, 3), (257, 8, 131)]}
    for first, width, value in [*fields[kind], *changes]:
        payload[first-1:first-1+width] = f'{value % (1 << width):0{width}b}'
    crc = 0
    for bit in payload:
        feedback = crc >> 23 ^ int(bit)
        crc = ((crc << 1) & 0xffffff) ^ (0x864cfb if feedback else 0)
    return dict(prn=3, type=kind, published=kind, bits=''.join(payload)+f'{crc:024b}', next_tow_s=next_sow)


class CnavTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.nav = Path(temp.name)/'day.rnx'
        self.nav.write_text(HEADER + record())
        self.frames = Path(temp.name)/'frames.json'
        self.pages = [page(10, 6), page(11, 12), page(30, 18)]

    def compare(self):
        self.frames.write_text(json.dumps({'3': self.pages}))
        return cnav.compare(self.nav, self.frames)['G03']

    def test_screen_counts_messages_and_distinct_prns(self):
        data = HEADER.replace('4.02', '4.00') + '> EPH G03 LNAV\n> EPH J01 CNAV\n'
        data += record() + record(4, 6)*2 + record(5, 7) + record(6, 0)
        path = self.nav.with_suffix('.rnx.gz')
        path.write_bytes(gzip.compress(data.encode('ascii')))
        self.assertEqual(cnav.screen(path), dict(file=path.name, prns=[3, 4, 5, 6], records=5,
                         flags={'001': 1, '110': 2, '111': 1, '000': 1},
                         l5_healthy_records=3, l5_healthy_prns=[4, 6]))

    def test_empty_truncated_and_invalid_data(self):
        for data in (HEADER, HEADER+record()[:-44], HEADER+record(health=8), HEADER+record(health=1.5),
                     HEADER+record().replace('G03 2026', 'G01 2026'), HEADER.replace('4.02', '3.05')+record()):
            self.nav.write_text(data)
            with self.assertRaises(ValueError):
                cnav.screen(self.nav)

    def test_signed_orbit_delay_and_unhealthy_broadcast(self):
        result = self.compare()
        self.assertEqual((result['clock_week'], result['toc'], result['health']), (2435, 0, 1))
        self.assertEqual(result['comparisons'], 34)

    def test_wrong_week_and_rollover(self):
        self.pages[0] = page(10, 6, [(39, 13, 2434)])
        with self.assertRaisesRegex(ValueError, 'week differs'):
            self.compare()
        self.pages[0] = page(10, 0, [(39, 13, 2434)])
        self.assertEqual(self.compare()['clock_week'], 2435)
        self.nav.write_text(HEADER+record(week=2435-256))
        with self.assertRaisesRegex(ValueError, 'wnop differs'):
            self.compare()

    def test_crc_valid_but_fields_disagree(self):
        for index, change, label in [(0, (54, 1, 0), 'health'), (1, (180, 24, 256), 'crs'),
                                     (2, (72, 26, -1), 'af0'), (2, (180, 13, -3), 'isc_l5q'),
                                     (1, (39, 11, 1), 'reference times')]:
            original = self.pages[index]
            self.pages[index] = page(original['type'], original['next_tow_s'], [change])
            with self.assertRaisesRegex(ValueError, label):
                self.compare()
            self.pages[index] = original

    def test_requires_complete_unique_reference_and_valid_pages(self):
        for data in (record(4), record()*2):
            self.nav.write_text(HEADER+data)
            with self.assertRaisesRegex(ValueError, 'matching records'):
                self.compare()
        self.nav.write_text(HEADER+record())
        self.pages[2] = page(30, 6000)
        with self.assertRaisesRegex(ValueError, 'fit interval'):
            self.compare()
        self.pages.pop()
        with self.assertRaisesRegex(ValueError, 'MT30'):
            self.compare()
        self.pages[0]['bits'] = self.pages[0]['bits'][:-1] + str(1-int(self.pages[0]['bits'][-1]))
        with self.assertRaisesRegex(ValueError, 'CRC'):
            self.compare()


if __name__ == '__main__':
    unittest.main()
