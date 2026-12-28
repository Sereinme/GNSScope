"""Exercise the release script with disposable bundles and simulated hdiutil failures."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


BUSY = 'hdiutil: create failed - Resource busy'


@unittest.skipUnless(os.name == 'posix' and shutil.which('bash'), 'requires POSIX and Bash')
class MacPackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve() / '打包 test'
        self.scripts = self.root / 'scripts'
        self.scripts.mkdir(parents=True)
        self.script = self.scripts / 'package-macos-release.sh'
        shutil.copy(Path(__file__).with_name(self.script.name), self.script)
        manifest = self.root / 'crates/gnsscope/Cargo.toml'
        manifest.parent.mkdir(parents=True)
        manifest.write_text('version = "1.2.3-dev.1"\n')
        (self.root / 'GNSScope.app').mkdir()
        self.dist = self.root / 'target/release/dist'
        self.dist.mkdir(parents=True)
        self.dmg = self.dist / f'GNSScope-v1.2.3-dev.1-macos-{os.uname().machine}.dmg'
        self.dmg.write_text('previous')
        self.stub('package-macos.sh', '[[ $1 == --skip-build ]]\necho "$PWD/GNSScope.app"')
        self.stub('ditto', 'cp -R "$1" "$2"')
        self.stub('sleep', 'echo "wait $1" >> events')
        self.stub('hdiutil', r'''
image="${!#}"
echo "$1" >> events
[[ $(cat "$DEST") == previous ]]
case "$1" in
    create)
        [[ "$LC_ALL" == C && ! -e "$image" && -d "$5/GNSScope.app" ]]
        [[ $(readlink "$5/Applications") == /Applications ]]
        echo 'hdiutil: WARNING: deprecated syntax' >&2
        echo partial > "$image"
        attempt=$(grep -c '^create$' events)
        error=$(sed -n "${attempt}p" failures)
        if [[ -n "$error" ]]; then
            echo "$error" >&2
            exit 17
        fi
        echo complete > "$image"
        ;;
    verify)
        [[ $(cat "$image") == complete ]]
        if [[ -n "$VERIFY_ERROR" ]]; then
            echo "$VERIFY_ERROR" >&2
            exit 19
        fi
        ;;
    *) exit 20 ;;
esac
''')

    def stub(self, name, body):
        path = self.scripts / name
        path.write_text('#!/usr/bin/env bash\nset -eu\n' + body + '\n')
        path.chmod(0o755)

    def invoke(self, verify_error=''):
        env = dict(os.environ, PATH=f'{self.scripts}:{os.environ["PATH"]}',
                   DEST=str(self.dmg), VERIFY_ERROR=verify_error)
        return subprocess.run(['bash', self.script, '--skip-build'], env=env,
                              cwd=self.root, text=True, capture_output=True, timeout=15)

    def package(self, failures, events, status, verify_error=''):
        (self.root / 'failures').write_text('\n'.join(failures) + '\n')
        result = self.invoke(verify_error)
        self.assertEqual(result.returncode, status, result.stderr)
        self.assertEqual((self.root / 'events').read_text().splitlines(), events)
        self.assertEqual(result.stdout, '' if status else f'{self.dmg}\n')
        self.assertEqual(self.dmg.read_text(), 'previous' if status else 'complete\n')
        self.assertEqual(list(self.dist.iterdir()), [self.dmg])
        self.assertEqual(result.stderr.count('hdiutil: WARNING:'), events.count('create'))
        self.assertEqual(result.stderr.count(BUSY), failures.count(BUSY) + (verify_error == BUSY))
        return result.stderr

    def test_first_attempt_succeeds(self):
        self.package([], ['create', 'verify'], 0)

    def test_transient_busy_uses_fresh_images(self):
        self.package([BUSY] * 2, ['create', 'wait 1', 'create', 'wait 2', 'create', 'verify'], 0)

    def test_persistent_busy_preserves_old_image(self):
        self.package([BUSY] * 3, ['create', 'wait 1', 'create', 'wait 2', 'create'], 17)

    def test_other_error_stops_retries(self):
        other = 'hdiutil: create failed - No space left on device'
        errors = self.package([BUSY, other], ['create', 'wait 1', 'create'], 17)
        self.assertIn(other, errors)

    def test_unrelated_busy_message_is_fatal(self):
        other = 'unrelated file: Resource busy'
        self.assertIn(other, self.package([other], ['create'], 17))

    def test_verification_never_retries(self):
        self.package([], ['create', 'verify'], 19, verify_error=BUSY)

    def test_directory_at_destination_is_rejected(self):
        self.dmg.unlink()
        self.dmg.mkdir()
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('DMG destination is a directory', result.stderr)
        self.assertEqual(list(self.dmg.iterdir()), [])
