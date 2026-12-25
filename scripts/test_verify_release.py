"""Offline regression tests for the release verifier. Never invoke gh or download packages."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import verify_release as release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.tag = 'v1.20.3'
        self.ref = 'refs/tags/' + self.tag
        self.commit = 'f' * 40
        self.packages = {f'GNSScope-{self.tag}-{suffix}': hashlib.sha256(suffix.encode()).hexdigest()
                         for suffix in release.SUFFIXES}
        self.sums = ''.join(f'{sha}  {name}\n' for name, sha in self.packages.items())
        self.files = {f'GNSScope-{self.tag}-{s}': s.encode() for s in release.SUFFIXES}
        self.files[release.SUMS] = self.sums.encode()
        self.info = dict(id=1, name='GNSScope ' + self.tag, tag_name=self.tag, draft=False, prerelease=False,
                         html_url=f'{release.URL}/releases/tag/{self.tag}', published_at='2026-01-01T00:00:00Z',
                         assets=[dict(name=n, id=i, state='uploaded', size=len(data),
                                      digest='sha256:' + hashlib.sha256(data).hexdigest(),
                                      browser_download_url=f'{release.URL}/releases/download/{self.tag}/{n}')
                                 for i, (n, data) in enumerate(self.files.items())])
        self.build = dict(externalParameters=dict(workflow=dict(path=release.WORKFLOW, ref=self.ref,
                                                                 repository=release.URL)),
                          internalParameters=dict(github=dict(event_name='push', runner_environment='github-hosted')),
                          resolvedDependencies=[dict(uri=f'git+{release.URL}@{self.ref}', digest=dict(gitCommit=self.commit))])
        self.run = release.URL + '/actions/runs/123/attempts/2'
        self.builder = dict(id=f'{release.URL}/{release.WORKFLOW}@{self.ref}')
        self.statement = dict(_type='https://in-toto.io/Statement/v1', predicateType='https://slsa.dev/provenance/v1',
                              subject=[dict(name=n, digest=dict(sha256=h)) for n, h in self.packages.items()],
                              predicate=dict(buildDefinition=self.build, runDetails=dict(builder=self.builder,
                                                                                         metadata=dict(invocationId=self.run))))
        self.records = [dict(verificationResult=dict(statement=self.statement))]

    def test_stable_only(self):
        self.assertEqual(release.stable_tag(self.tag), self.tag)
        for bad in ('', 'v1.2.3-dev.1', 'v1.02.3', 'v1.2.3+local', '1.2.3', 'v1.2.3/foo'):
            with self.subTest(tag=bad), self.assertRaises(ValueError):
                release.stable_tag(bad)

    def test_release_identity_and_asset_set(self):
        self.assertEqual(set(release.assets(self.info, self.tag)), set(self.files))
        for change in [dict(tag_name='v1.2.2'), dict(draft=True), dict(prerelease=True), dict(name='other'),
                       dict(assets=self.info['assets'][:-1]), dict(assets=self.info['assets'] * 2)]:
            with self.assertRaises(ValueError):
                release.assets(dict(self.info, **change), self.tag)
        for change in [dict(state='new'), dict(digest=None), dict(browser_download_url='https://example.com')]:
            copy = deepcopy(self.info)
            copy['assets'][0].update(change)
            with self.assertRaises(ValueError):
                release.assets(copy, self.tag)

    def test_manifest_requires_unique_exact_set(self):
        release.check_sums(self.sums, self.packages)
        for bad in [self.sums[1:], self.sums * 2, self.sums.split('\n', 1)[1], self.sums.replace('  ', ' '),
                    self.sums.replace('GNSScope-', '../GNSScope-'), '0' * 64 + self.sums[64:]]:
            with self.assertRaises(ValueError):
                release.check_sums(bad, self.packages)

    def test_wrong_download_or_length(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / release.SUMS
            for bad in (b'', b'x' * len(self.sums)):
                path.write_bytes(bad)
                with self.assertRaises(ValueError):
                    release.check_file(path, self.info['assets'][-1])

    def test_tag_commit_mismatch(self):
        with patch.object(release, 'api', return_value=dict(ref=self.ref, object=dict(type='commit', sha='0' * 40))):
            with self.assertRaisesRegex(ValueError, 'point'):
                release.verify_tag(self.tag, self.commit)

    def test_timeout_retries_into_a_different_file(self):
        def transfer(command, stdout, **kwargs):
            if stdout.name.endswith('.0.part'):
                stdout.write(b'incomplete')
                raise subprocess.TimeoutExpired(command, 1)
            stdout.write(b'complete')
            return subprocess.CompletedProcess(command, 0)

        with tempfile.TemporaryDirectory() as d, patch.object(subprocess, 'run', side_effect=transfer), patch('builtins.print'):
            path = Path(d) / 'asset'
            release.gh('api', 'test', output=path)
            self.assertEqual(path.read_bytes(), b'complete')
            self.assertEqual((Path(d) / 'asset.0.part').read_bytes(), b'incomplete')

    def test_failed_verification_retains_summary(self):
        with tempfile.TemporaryDirectory() as d, patch.object(release, 'new_output', return_value=Path(d)), \
                patch.object(release, 'api', side_effect=RuntimeError('unavailable')), patch('builtins.print'), \
                patch.object(sys, 'argv', ['verify_release.py', '--tag', self.tag, '--commit', self.commit]):
            self.assertEqual(release.main(), 1)
            report = json.loads((Path(d) / 'summary.json').read_bytes())
            self.assertFalse(report['passed'])
            self.assertEqual(report['error'], 'unavailable')

    def test_transfer_error_preserves_only_partial_files(self):
        for reason, attempts in [(b'HTTP 403', 1), (b'HTTP 503', 2), (b'unexpected EOF', 2)]:
            result = subprocess.CompletedProcess([], 1, stderr=reason)
            with self.subTest(reason=reason), tempfile.TemporaryDirectory() as d, patch('builtins.print'), \
                    patch.object(subprocess, 'run', return_value=result) as run:
                output = Path(d) / 'failed'
                with self.assertRaisesRegex(RuntimeError, reason.decode()):
                    release.gh('api', 'test', output=output)
                self.assertEqual(run.call_count, attempts)
                self.assertFalse(output.exists())
                self.assertEqual(len(list(Path(d).glob('*.part'))), attempts)

    def test_release_changed_during_download(self):
        changed = deepcopy(self.info)
        changed['assets'][0]['id'] += 99

        def fake(*args, output=None):
            if output is not None:
                output.write_bytes(self.files[output.name])
            else:
                return self.records

        with tempfile.TemporaryDirectory() as d, patch('builtins.print'), patch.object(release, 'gh', side_effect=fake), \
                patch.object(release, 'verify_tag', return_value=self.commit), \
                patch.object(release, 'api', side_effect=[self.info, changed]):
            with self.assertRaisesRegex(ValueError, 'Release changed'):
                release.verify(self.tag, self.commit, False, Path(d))

    def test_wrong_attestation(self):
        def check():
            return release.provenance(self.records, self.tag, self.commit, self.packages)
        self.assertEqual(check(), [self.run])
        for obj, change in [(self.statement, dict(subject=[])), (self.statement, dict(predicateType='other')),
                            (self.builder, dict(id='other')), (self.statement, dict(_type='other')),
                            (self.build['internalParameters']['github'], dict(runner_environment='self-hosted')),
                            (self.build['externalParameters']['workflow'], dict(path='.github/workflows/other.yml')),
                            (self.build['externalParameters']['workflow'], dict(ref='refs/heads/main')),
                            (self.build, dict(resolvedDependencies=[]))]:
            with patch.dict(obj, change), self.assertRaises(ValueError):
                check()

    def test_full_verification_pins_source_and_saves_proofs(self):
        def fake(*args, output=None):
            if output is not None:
                item = self.info['assets'][int(args[1].split('/')[-1])]
                self.assertEqual(output.name, item['name'])
                self.assertEqual(args[-1], 'Accept: application/octet-stream')
                output.write_bytes(self.files[output.name])
                return None
            if args[0] == 'api':
                if '/git/ref/' in args[1]:
                    return dict(ref=self.ref, object=dict(type='tag', sha='1' * 40))
                if '/git/tags/' in args[1]:
                    return dict(tag=self.tag, sha='1' * 40, object=dict(type='commit', sha=self.commit))
                return self.info
            self.assertEqual(args[:2], ('attestation', 'verify'))
            for flag, value in [('--repo', release.REPO), ('--source-ref', self.ref), ('--source-digest', self.commit),
                                ('--signer-workflow', release.REPO + '/' + release.WORKFLOW)]:
                self.assertEqual(args[args.index(flag) + 1], value)
            self.assertIn('--deny-self-hosted-runners', args)
            return self.records
        with tempfile.TemporaryDirectory() as d, patch.object(release, 'gh', side_effect=fake) as gh, patch('builtins.print'):
            result = release.verify(self.tag, self.commit, True, Path(d))
            self.assertEqual(result['packages'], self.packages)
            self.assertEqual(result['verified_attestations'], 6)
            self.assertEqual(len(list((Path(d) / 'attestations').glob('*.json'))), 6)
            gh.assert_any_call('api', 'repos/' + release.REPO + '/releases/latest')


if __name__ == '__main__':
    unittest.main()
