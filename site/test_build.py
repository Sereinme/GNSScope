"""Offline regression checks for release ingestion and the bilingual reference."""

import json
import re
import unittest

import build


class ReleaseHistory(unittest.TestCase):
    def test_publication_order_and_latest_are_independent(self):
        new = dict(tag_name='v91.0.0', published_at='2026-12-25T20:00:00Z',
                   draft=False, prerelease=False, body='One.\r\nTwo <items>.\r\n\r\n中文简介。\r\n## Downloads\r\nPrivate')
        pages = [[dict(new, draft=True, published_at=None), dict(new, prerelease=True),
                  dict(new, tag_name='v91.0.0-rc.1'),
                  dict(new, tag_name='v0.8.5', published_at='2026-12-25T19:33:49Z', body=None)], [new]]
        history = build.release_history(pages, 'v0.8.5')
        self.assertEqual([tag for tag, _ in history], ['v91.0.0', 'v0.8.5'])
        self.assertEqual(history[0][1][1], {'en': 'One. Two <items>.', 'zh': '中文简介。'})
        text = json.loads((build.SITE / 'en.json').read_text(encoding='utf-8'))
        html = build.changelog(history, 'en', 'v0.8.5', text)['article']
        self.assertIn('Two &lt;items&gt;', html)
        self.assertIn('href="#v0.8.5">v0.8.5</a><span>Latest</span>', html)
        self.assertEqual(html.count('<span>Latest</span>'), 1)
        self.assertNotIn('Private', html)

    def test_inconsistent_or_untranslated_history_stops_publication(self):
        release = dict(tag_name='v91.0.1', published_at='2026-12-26T12:30:00Z',
                       draft=False, prerelease=False, body='English only')
        with self.assertRaisesRegex(ValueError, 'bilingual'):
            build.release_history([[release]], 'v91.0.1')
        with self.assertRaisesRegex(ValueError, 'missing'):
            build.release_history([[]], 'v91.0.1')
        release['body'] = 'English\n中文'
        with self.assertRaisesRegex(ValueError, 'Duplicate'):
            build.release_history([[release], [release]], 'v91.0.1')


class Reference(unittest.TestCase):
    def test_defaults_and_limits_match_across_languages(self):
        def table_values(lang):
            source = (build.SITE / f'guide.{lang}.md').read_text(encoding='utf-8')
            values = []
            for line in source.splitlines():
                if not line.startswith('| '):
                    continue
                _, name, default, purpose, _ = line.split('|')
                self.assertTrue(name.strip() and default.strip() and purpose.strip())
                setting = {'开': 'On', '关': 'Off'}.get(default.strip(), default.strip())
                numbers = r'[0-9]+(?:\.[0-9]+)?'
                values.append((setting if setting in ('On', 'Off') else re.findall(numbers, setting),
                               re.findall(numbers, purpose)))
            return values

        en = table_values('en')
        self.assertTrue(en)
        self.assertEqual(en, table_values('zh'))
