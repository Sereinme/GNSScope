"""Unit tests for scripts/check-u4-export.py version handling (issue #58).

Run with python3 -B scripts/test_check_u4_export.py. Only pure helpers and the
samples under scripts/fixtures/u4-export are used; the desktop application and
recording libraries are not started or read.
"""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
FIXTURES = HERE / 'fixtures' / 'u4-export'
spec = importlib.util.spec_from_file_location('check_u4_export', HERE / 'check-u4-export.py')
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)
MISSING = object()


def sample(name):
    return FIXTURES / name


def exports_map(**overrides):
    """Five export audits; each override replaces that export's version (MISSING drops the key)."""
    result = {}
    for name in checker.EXPORT_NAMES:
        value = overrides.get(name, '0.8.0-dev.1')
        entry = dict(passed=True)
        if value is not MISSING:
            entry['version'] = value
        result[name] = entry
    return result


def keys(problems):
    return [key for key, _ in problems]


class VersionFormatTests(unittest.TestCase):
    def test_accepts_current_and_historical_versions(self):
        for value in ('0.8.0-dev.1', '0.7.0', '0.8.0', '1.0.0-rc.1+build.5', '0.0.0'):
            with self.subTest(value=value):
                self.assertTrue(checker.valid_version(value))

    def test_rejects_invalid_versions(self):
        for value in ('', ' ', ' 0.7.0', '0.7.0 ', 'v0.7.0', '0.7', '0.7.0-', '0.7.0-01',
                      'latest', None, 0.7, ['0.7.0']):
            with self.subTest(value=value):
                self.assertFalse(checker.valid_version(value))


class ManifestTests(unittest.TestCase):
    def test_reads_package_version_and_ignores_dependency_versions(self):
        self.assertEqual(checker.manifest_version(sample('Cargo-current.toml')), '0.8.0-dev.1')
        self.assertEqual(checker.manifest_version(sample('Cargo-legacy-0.7.0.toml')), '0.7.0')

    def test_missing_manifest_cases(self):
        for name in ('Cargo-missing-version.toml', 'Cargo-missing-package.toml', 'Cargo-absent.toml'):
            with self.subTest(name=name):
                with self.assertRaises(checker.VersionError) as caught:
                    checker.manifest_version(sample(name))
                self.assertEqual(caught.exception.key, 'version-missing:cargo-toml')

    def test_invalid_manifest_cases(self):
        for name in ('Cargo-duplicate-version.toml', 'Cargo-non-string.toml',
                     'Cargo-invalid-version.toml', 'Cargo-whitespace-version.toml'):
            with self.subTest(name=name):
                with self.assertRaises(checker.VersionError) as caught:
                    checker.manifest_version(sample(name))
                self.assertEqual(caught.exception.key, 'version-invalid:cargo-toml')

    def test_project_manifest_default(self):
        self.assertEqual(checker.MANIFEST, checker.ROOT / 'crates/gnsscope/Cargo.toml')
        version, source = checker.resolve_version(None)
        self.assertEqual(source, 'cargo-toml')
        self.assertEqual(version, checker.manifest_version(checker.MANIFEST))
        self.assertTrue(checker.valid_version(version))


class ResolveTests(unittest.TestCase):
    def test_explicit_version_overrides_manifest(self):
        legacy = sample('Cargo-legacy-0.7.0.toml')
        self.assertEqual(checker.resolve_version('0.8.0-dev.1', legacy), ('0.8.0-dev.1', 'explicit'))
        self.assertEqual(checker.resolve_version('0.7.0', legacy), ('0.7.0', 'explicit'))
        self.assertEqual(checker.resolve_version('0.7.0', sample('Cargo-absent.toml')), ('0.7.0', 'explicit'))

    def test_default_reads_manifest(self):
        self.assertEqual(checker.resolve_version(None, sample('Cargo-current.toml')), ('0.8.0-dev.1', 'cargo-toml'))
        self.assertEqual(checker.resolve_version(None, sample('Cargo-legacy-0.7.0.toml')), ('0.7.0', 'cargo-toml'))

    def test_explicit_invalid_versions(self):
        for value in ('', ' ', 'v0.7.0', ' 0.7.0', '0.8.0-dev.1 ', '0.8'):
            with self.subTest(value=value):
                with self.assertRaises(checker.VersionError) as caught:
                    checker.resolve_version(value, sample('Cargo-current.toml'))
                self.assertEqual(caught.exception.key, 'version-invalid:expected')


class ExportedReportTests(unittest.TestCase):
    def test_sample_reports(self):
        expected = {
            'report-0.8.0-dev.1.json': '0.8.0-dev.1',
            'report-0.7.0.json': '0.7.0',
            'report-missing-version.json': None,
            'report-null-version.json': None,
            'report-empty-version.json': '',
            'report-invalid-version.json': 'v0.8.0-dev.1',
            'report-whitespace-version.json': ' 0.8.0-dev.1 ',
            'report-numeric-version.json': 80,
        }
        for name, version in expected.items():
            with self.subTest(name=name):
                self.assertEqual(checker.read_version(sample(name)), version)

    def test_non_object_report_has_no_version(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'report.json'
            path.write_text(json.dumps([{'version': '0.8.0-dev.1'}]), encoding='utf-8')
            self.assertIsNone(checker.read_version(path))

    def test_capture_version_is_idempotent_and_tolerates_missing_or_bad_files(self):
        with tempfile.TemporaryDirectory() as folder:
            audit = {}
            checker.capture_version(audit, sample('report-0.7.0.json'))
            self.assertEqual(audit, {'version': '0.7.0'})
            checker.capture_version(audit, sample('report-0.8.0-dev.1.json'))
            self.assertEqual(audit, {'version': '0.7.0'})
            missing, bad = {}, {}
            checker.capture_version(missing, Path(folder) / 'absent.json')
            self.assertEqual(missing, {})
            broken = Path(folder) / 'broken.json'
            broken.write_text('{', encoding='utf-8')
            checker.capture_version(bad, broken)
            self.assertEqual(bad, {})


class VersionCheckTests(unittest.TestCase):
    def test_five_groups_named_in_order(self):
        self.assertEqual(checker.EXPORT_NAMES, ('cn0', 'residual', 'height', 'trajectory', 'rms'))

    def test_current_version_passes_all_five(self):
        self.assertEqual(checker.check_versions(exports_map(), '0.8.0-dev.1'), [])

    def test_historical_version_passes_with_expected_0_7_0(self):
        historical = exports_map(**{name: '0.7.0' for name in checker.EXPORT_NAMES})
        self.assertEqual(checker.check_versions(historical, '0.7.0'), [])

    def test_deliberately_wrong_expected_version_fails(self):
        historical = exports_map(**{name: '0.7.0' for name in checker.EXPORT_NAMES})
        problems = checker.check_versions(historical, '0.8.0-dev.1')
        self.assertEqual(keys(problems), [f'version-mismatch:{name}' for name in checker.EXPORT_NAMES])

    def test_single_group_mismatch_is_reported_by_group(self):
        problems = checker.check_versions(exports_map(cn0='0.7.0'), '0.8.0-dev.1')
        self.assertEqual(keys(problems), ['version-mismatch:cn0'])
        self.assertIn('expected 0.8.0-dev.1', problems[0][1])
        self.assertIn('found 0.7.0', problems[0][1])

    def test_missing_versions_are_reported_separately_per_group(self):
        exports = exports_map(
            cn0=checker.read_version(sample('report-missing-version.json')),
            residual=None,
            rms='',
            height=MISSING,
        )
        problems = checker.check_versions(exports, '0.8.0-dev.1')
        self.assertEqual(keys(problems), ['version-missing:cn0', 'version-missing:residual', 'version-missing:rms'])

    def test_invalid_versions_are_reported_separately_per_group(self):
        exports = exports_map(
            cn0=checker.read_version(sample('report-invalid-version.json')),
            residual=checker.read_version(sample('report-whitespace-version.json')),
            height=checker.read_version(sample('report-numeric-version.json')),
        )
        problems = checker.check_versions(exports, '0.8.0-dev.1')
        self.assertEqual(keys(problems), ['version-invalid:cn0', 'version-invalid:residual', 'version-invalid:height'])

    def test_mismatch_kinds_do_not_overwrite_each_other(self):
        exports = exports_map(cn0='0.7.0', residual=None, height='v0.8.0-dev.1', trajectory='0.7.0')
        problems = checker.check_versions(exports, '0.8.0-dev.1')
        self.assertEqual(len(keys(problems)), len(set(keys(problems))))
        self.assertEqual(keys(problems), ['version-mismatch:cn0', 'version-missing:residual',
                                          'version-invalid:height', 'version-mismatch:trajectory'])

    def test_failed_verification_does_not_hide_version_problem(self):
        exports = exports_map(cn0='0.7.0')
        exports['cn0']['passed'] = False
        self.assertEqual(keys(checker.check_versions(exports, '0.8.0-dev.1')), ['version-mismatch:cn0'])

    def test_unattempted_group_is_skipped(self):
        exports = exports_map(rms=MISSING)
        del exports['height']
        self.assertEqual(checker.check_versions(exports, '0.8.0-dev.1'), [])

    def test_invalid_expected_version_raises(self):
        with self.assertRaises(checker.VersionError) as caught:
            checker.check_versions(exports_map(), 'v0.8.0-dev.1')
        self.assertEqual(caught.exception.key, 'version-invalid:expected')


class ExportCompatibilityTests(unittest.TestCase):
    def test_hardcoded_release_version_is_gone(self):
        text = (HERE / 'check-u4-export.py').read_text(encoding='utf-8')
        self.assertNotIn('0.7.0', text)
        self.assertIn('--expect-version', text)

    def test_formal_export_report_embeds_package_version(self):
        paper = (checker.ROOT / 'crates/gnsscope/src/workbench/paper.rs').read_text(encoding='utf-8')
        self.assertIn('"GNSScope.figure.v1"', paper)
        self.assertIn('"version":env!("CARGO_PKG_VERSION")', paper)
        version, source = checker.resolve_version(None)
        self.assertEqual(source, 'cargo-toml')
        self.assertTrue(checker.valid_version(version))

    def test_current_sample_is_five_group_report(self):
        with sample('report-0.8.0-dev.1.json').open(encoding='utf-8') as stream:
            report = json.load(stream)
        self.assertEqual(report['schema'], 'GNSScope.figure.v1')
        self.assertEqual(report['version'], checker.manifest_version(sample('Cargo-current.toml')))
        self.assertEqual(len(checker.EXPORT_NAMES), 5)


if __name__ == '__main__':
    unittest.main()
