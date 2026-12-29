"""Offline QA launcher regression tests. No desktop, actual runs or recordings needed."""
import importlib
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

import qa
import qa_common as common


class QaTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.out = self.root / 'qa' / '试验 1'
        config = patch.object(common, 'QA_ROOT', self.root / 'qa')
        config.start()
        self.addCleanup(config.stop)

    def test_new_output_is_private_and_never_reused(self):
        a, b = common.new_output(None), common.new_output(None)
        self.assertNotEqual(a, b)
        self.assertEqual(a.parent, common.QA_ROOT)
        with self.assertRaises(FileExistsError):
            common.new_output(a)
        self.assertEqual(common.fresh_directory(a, allow_empty=True), a)
        common.save(a / 'summary.json', {'original': True})
        with self.assertRaises(FileExistsError):
            common.save(a / 'summary.json', {})
        with self.assertRaises(ValueError):
            common.fresh_directory(a, allow_empty=True)
        self.assertEqual(json.loads((a / 'summary.json').read_bytes()), {'original': True})

    def test_legacy_roots_are_scoped(self):
        old = self.root / 'round6'
        for path in (old, old / 'run', common.QA_ROOT, self.out / '..' / 'file'):
            with self.subTest(path=path), self.assertRaises(ValueError):
                common.new_output(path)
        self.assertEqual(common.new_output(old / 'run', old), old / 'run')
        self.assertEqual(common.new_output(self.out, old), self.out)

    def test_reject_symlinked_parent_and_leaf(self):
        link = self.root / 'qa'
        try:
            link.symlink_to(self.root, target_is_directory=True)
        except OSError as error:
            self.skipTest(str(error))
        for path in (self.out, None):
            with self.assertRaises(ValueError):
                common.new_output(path)
        with self.assertRaises(ValueError):
            common.fresh_directory(link, allow_empty=True)
        self.assertFalse((self.root / self.out.name).exists())

    def test_copy_identified_by_content_and_checked_for_sidecars(self):
        db = self.root / 'copy.sqlite3'
        db.write_bytes(b'test')
        with patch.object(common, 'FOUR_RUN_SHA256', common.digest(db)):
            for suffix in ('-wal', '-journal'):
                sidecar = Path(str(db) + suffix)
                sidecar.write_bytes(b'changes')
                with self.assertRaisesRegex(ValueError, 'Uncheckpointed'):
                    common.four_run_digest(db)
                sidecar.write_bytes(b'')
            self.assertEqual(common.four_run_digest(db), common.digest(db))
            db.write_bytes(b'different')
            with self.assertRaisesRegex(ValueError, 'SHA-256'):
                common.four_run_digest(db)

    def test_cttc_override_and_fixture_layout(self):
        name = Path(common.CTTC) / (common.CTTC + '.dat')
        canonical, legacy = [self.root / d / name for d in ('data', 'target/rc060/verified/data')]
        with patch.object(common, 'FIXTURES', self.root), patch.dict(os.environ, GNSSCOPE_CTTC_IQ=''):
            self.assertEqual(common.cttc_iq(), canonical)
            for path in (legacy, canonical):
                path.parent.mkdir(parents=True)
                path.touch()
                self.assertEqual(common.cttc_iq(), path)
            os.environ['GNSSCOPE_CTTC_IQ'] = str(self.root / 'other')
            self.assertEqual(common.cttc_iq(), self.root / 'other')

    def test_catalog_covers_every_checker(self):
        with patch('sys.stdout', new_callable=io.StringIO) as stdout:
            self.assertEqual(qa.main(['--list']), 0)
        text = stdout.getvalue()
        self.assertIn('unittest discover', text)
        for script in qa.SCRIPTS.glob('check-*.py'):
            self.assertIn(script.name, text)

    def test_plan_checks_arguments_without_writes_or_launches(self):
        with patch.object(subprocess, 'run') as run, patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(['--plan', 'desktop', '--binary', sys.executable, '--out', str(self.out)]), 0)
            self.assertEqual(qa.main(['--plan', 'upgrade', 'l2c-export']), 2)
            for arg in ('--previous', '--upgrade-library', '--desktop', '--epochs', '--obs'):
                self.assertIn(arg, output.getvalue())
            run.assert_not_called()
            self.assertFalse(common.QA_ROOT.exists())

    def test_plan_deduplicates_in_order_and_rejects_existing_output(self):
        with patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(['--plan', 'native', 'desktop', 'smoke', '--binary', sys.executable]), 0)
            self.assertEqual(output.getvalue().splitlines(), ['native ready', 'smoke ready'])
        self.out.mkdir(parents=True)
        with patch('sys.stderr', io.StringIO()), self.assertRaises(SystemExit):
            qa.main(['--plan', 'native', '--out', str(self.out)])

    def test_windows_package_checks_reserved_stack_separately_from_initial_commit(self):
        check = importlib.import_module('check-release-smoke').check_windows_stack
        binary = self.root / 'GNSScope.exe'
        pe = bytearray(512)
        pe[:2] = b'MZ'
        struct.pack_into('<I', pe, 60, 192)
        pe[192:196] = b'PE\0\0'
        struct.pack_into('<H', pe, 192 + 24, 0x20b)
        with patch('sys.stdout', new_callable=io.StringIO):
            struct.pack_into('<QQ', pe, 192 + 24 + 72, 8 << 20, 4096)
            binary.write_bytes(pe)
            check(binary)
            struct.pack_into('<QQ', pe, 192 + 24 + 72, 1 << 20, 4096)
            binary.write_bytes(pe)
            with self.assertRaisesRegex(RuntimeError, 'stack reserve'):
                check(binary)
        for invalid in (pe[:30], pe[:300], pe[:216] + b'\x0b\x01' + pe[218:]):
            binary.write_bytes(invalid)
            with self.assertRaisesRegex(RuntimeError, 'header|PE32'):
                check(binary)

    def test_windows_frame_plan_only_runs_on_windows(self):
        args = ['--plan', 'windows-frame', '--binary', sys.executable]
        with patch('sys.stdout', new_callable=io.StringIO) as output, patch.object(subprocess, 'run') as run:
            with patch.object(sys, 'platform', 'darwin'):
                self.assertEqual(qa.main(args), 2)
            with patch.object(sys, 'platform', 'win32'):
                with patch.object(qa.shutil, 'which', return_value=None):
                    self.assertEqual(qa.main(args), 2)
                    self.assertIn('powershell.exe', output.getvalue())
                with patch.object(qa.shutil, 'which', return_value='powershell.exe'):
                    self.assertEqual(qa.main(args), 0)
            self.assertIn('requires Windows', output.getvalue())
            self.assertIn('windows-frame ready', output.getvalue())
            run.assert_not_called()

    def test_windows_accessibility_reads_both_hwnds_and_rejects_missing_or_stale_names(self):
        frame = importlib.import_module('check-windows-frame')
        handles = frame.w.HWND(123), frame.w.HWND(456)
        labels = {'open-settings': '设置…', 'commands': '命令',
                  'settings-general': '常规', 'settings-appearance': '外观'}
        with patch.object(subprocess, 'check_output') as query:
            query.return_value = json.dumps(labels, ensure_ascii=False).encode('utf-8-sig')
            self.assertEqual(frame.accessible_controls(*handles), labels)
            self.assertEqual(query.call_args.args[0][-2:], ['123', '456'])
            for bad in ({}, dict(labels, commands='Commands'), dict(labels, commands='')):
                query.return_value = json.dumps(bad).encode()
                with self.assertRaisesRegex(ValueError, 'UI Automation'):
                    frame.accessible_controls(*handles)

    def test_windows_icon_read_waits_for_startup_but_hit_test_fails_fast(self):
        frame = importlib.import_module('check-windows-frame')
        with patch.object(frame, 'user', create=True) as user:
            send = user.SendMessageTimeoutW
            for size in (0, 1):
                frame.message(1, frame.WM_GETICON, size)
                self.assertEqual(send.call_args.args[4:6], (frame.SMTO_ERRORONEXIT, 35000))
            frame.message(1, frame.WM_NCHITTEST)
            self.assertEqual(send.call_args.args[4:6], (frame.SMTO_ABORTIFHUNG, 5000))
            send.reset_mock()
            send.return_value = 0
            with self.assertRaisesRegex(ValueError, '0x7f within 35000 ms'):
                frame.message(1, frame.WM_GETICON)
            send.assert_called_once()

    def test_restore_requires_a_stable_visible_client_and_rejects_a_stuck_window(self):
        frame = importlib.import_module('check-windows-frame')
        restored = dict(client=[160, 120, 744, 488], dpi=96, maximized=False, minimized=False, visible=True)
        zoomed = dict(restored, maximized=True, client=[0, 0, 1920, 1080])
        events = []
        check = frame.settled_state(1, False, lambda event, **state: events.append(state))
        samples = [zoomed] * 4 + [dict(zoomed, maximized=False), dict(restored, minimized=True),
                                 dict(restored, visible=False), dict(restored, dpi=120), restored, restored]
        with patch.object(frame, 'geometry', side_effect=samples):
            self.assertTrue(all(not check() for _ in samples[:-1]))
            self.assertTrue(check())
        self.assertEqual(events, samples[3:-1])

    def test_both_caption_paths_check_the_hit_and_release_once(self):
        frame = importlib.import_module('check-windows-frame')
        state = dict(client=[32, 64, 744, 488], dpi=96)
        for kind, event, param, point in [('captured', frame.WM_LBUTTONUP, 0, frame.coordinates(675, 22)),
                                           ('nonclient', frame.WM_NCLBUTTONUP, frame.HTMAXBUTTON, 123)]:
            with patch.object(frame, 'user', create=True) as user, patch.object(frame, 'geometry', return_value=state), \
                    patch.object(frame, 'position', return_value=123), \
                    patch.object(frame, 'message', return_value=frame.HTMAXBUTTON) as message:
                trace = Mock()
                frame.caption(1, frame.HTMAXBUTTON, kind, trace)
                message.assert_called_once_with(1, frame.WM_NCHITTEST, 0, 123)
                self.assertEqual([call.args for call in user.PostMessageW.call_args_list], [
                    (1, frame.WM_NCLBUTTONDOWN, frame.HTMAXBUTTON, 123), (1, event, param, point)])
                trace.assert_called_with('queued', release=kind)
                message.reset_mock()
                user.PostMessageW.reset_mock()
                message.return_value = frame.HTCLIENT
                with self.assertRaisesRegex(ValueError, 'expected hit'):
                    frame.caption(1, frame.HTMAXBUTTON, kind, trace)
                message.assert_called_once()
                user.PostMessageW.assert_not_called()

    def test_caption_rejects_either_failed_post_without_retry(self):
        frame = importlib.import_module('check-windows-frame')
        state = dict(client=[32, 64, 744, 488], dpi=96)
        for results, event in [([0], frame.WM_NCLBUTTONDOWN), ([1, 0], frame.WM_LBUTTONUP)]:
            with patch.object(frame, 'user', create=True) as user, patch.object(frame, 'geometry', return_value=state), \
                    patch.object(frame, 'position', return_value=123), patch.object(frame, 'message', return_value=frame.HTMAXBUTTON):
                user.PostMessageW.side_effect = results
                trace = Mock()
                with self.assertRaisesRegex(ValueError, f'caption message {event:#x}'):
                    frame.caption(1, frame.HTMAXBUTTON, 'captured', trace)
                self.assertEqual(user.PostMessageW.call_count, len(results))
                self.assertEqual([c.args[0] for c in trace.call_args_list], ['hit'])

    def test_queued_restore_still_fails_after_35_seconds_if_window_stays_maximized(self):
        frame = importlib.import_module('check-windows-frame')
        zoomed = dict(client=[0, 0, 1024, 728], dpi=96, maximized=True, minimized=False, visible=True)
        process = Mock()
        process.poll.return_value = None
        with patch.object(frame, 'geometry', return_value=zoomed) as geometry, patch.object(frame, 'time') as clock:
            clock.monotonic.side_effect = [100, 100, 100.1, 134.99, 135]
            with self.assertRaisesRegex(RuntimeError, 'Failed to restore settings, exit status None'):
                frame.wait_for(process, frame.settled_state(1, False, Mock()), 'restore settings')
            self.assertEqual(geometry.call_count, 3)

    def test_invalid_fixture_never_launches(self):
        wrong = self.root / 'wrong.sqlite3'
        wrong.write_bytes(b'not the frozen library')
        with patch.object(subprocess, 'run') as run:
            code, report = self.launch({'workspace': qa.Check(('unused',), files=(wrong,))})
        self.assertEqual(code, 1)
        self.assertIn('SHA-256', report['results']['workspace']['details'][0])
        run.assert_not_called()

    def test_replay_needs_matching_ini_before_launch(self):
        iq = self.root / 'File_L1C(A).dat'
        iq.touch()
        ini = iq.with_suffix('.ini')
        args = ['--plan', 'replay', 'l1-clock', '--binary', sys.executable]
        with patch.object(sys, 'platform', 'darwin'), patch.object(common, 'LABSAT', self.root), \
                patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(args), 2)
            self.assertIn('File_L1C(A).ini', output.getvalue())
            self.assertIn('l1-clock missing', output.getvalue())
            ini.write_bytes(b'wrong format')
            self.assertEqual(qa.main(args), 1)
            self.assertIn('l1-clock failed', output.getvalue())
            with patch.object(common, 'LABSAT_L1_INI_SHA256', common.digest(ini)):
                self.assertEqual(qa.main(args), 0)
        self.assertFalse(common.QA_ROOT.exists())

    def test_invalid_cli_is_rejected_early(self):
        for args in (['no-such-check'], ['smoke', '--expect-version', 'v1.2.3'], ['--out', str(self.root)],
                     ['b1i-fgi-ui', 'b1i-fgi'], ['component-ui', 'b1i-fgi-full'], ['l1c-skydel-ui', 'l1c-motion'],
                     ['l2c-full', '--epochs', 'stale.csv'], ['l2c-full', 'l2c-ui'],
                     ['l2c-core', 's4', '--obs', 'stale.csv'], ['l5', '--truth', 'wrong.csv'],
                     ['s4', '--reference', 'wrong-dir']):
            with self.subTest(args=args), patch('sys.stderr', io.StringIO()), self.assertRaises(SystemExit) as error:
                qa.main(args)
            self.assertEqual(error.exception.code, 2)
        self.assertFalse(common.QA_ROOT.exists())

    def test_fgi_short_input_never_counts_as_full_or_unblocks_desktop(self):
        raw = self.root / 'input.dat'
        pocket = self.root / 'pocket.py'
        pocket.touch()
        binary = self.root / 'examples' / ('b1i_pvt' + qa.EXE)
        binary.parent.mkdir()
        binary.touch(mode=0o700)
        env = dict(GNSSCOPE_FGI_B1I=str(raw), S1_REFERENCE=str(pocket))
        args = ['--plan', 'b1i-fgi-ui', 'b1i-fgi', 'b1i-fgi-full', '--binary', sys.executable]
        with patch.dict(os.environ, env), patch.object(qa, 'BUILD', self.root), patch.object(sys, 'platform', 'darwin'), \
                patch.object(common, 'FGI_B1I_PREFIX', 4), patch.object(common, 'FGI_B1I_BYTES', 8), \
                patch.object(qa.importlib.util, 'find_spec'), patch.object(subprocess, 'run') as run:
            for size, code, status in [(3, 2, 'missing'), (4, 2, 'missing'), (8, 0, 'ready'), (9, 1, 'failed')]:
                raw.write_bytes(bytes(size))
                with self.subTest(size=size), patch('sys.stdout', new_callable=io.StringIO) as output:
                    self.assertEqual(qa.main(args), code)
                    lines = output.getvalue().splitlines()
                    self.assertTrue(lines[0].startswith('b1i-fgi ' + ('ready' if size >= 4 else 'missing')))
                    self.assertTrue(lines[1].startswith('b1i-fgi-full ' + status))
                    self.assertEqual(lines[2], 'b1i-fgi-ui ' + ('not_run requires b1i-fgi-full' if code else 'ready'))
            run.assert_not_called()
        self.assertFalse(common.QA_ROOT.exists())

    def test_fgi_desktop_plan_accepts_only_its_own_saved_inputs(self):
        folder = self.root / 'b1i-fgi-full'
        (folder / 'parallel').mkdir(parents=True)
        for name in ('summary.json', 'b1i.iq', 'parallel/epochs.csv', 'parallel/observations.csv'):
            (folder / name).touch()
        args = ['--plan', 'b1i-fgi-ui', '--binary', sys.executable, '--component-results', str(self.root)]
        with patch.object(sys, 'platform', 'darwin'), patch.object(qa.importlib.util, 'find_spec'), \
                patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(args), 2)
            self.assertIn('frames.csv', output.getvalue())
            (folder / 'parallel/frames.csv').touch()
            self.assertEqual(qa.main(args), 0)
        self.assertFalse(common.QA_ROOT.exists())

    def test_skydel_requires_complete_iq_and_independent_results_before_replay(self):
        binary = self.root / 'examples' / ('l1c_pvt' + qa.EXE)
        binary.parent.mkdir()
        binary.touch(mode=0o700)
        sizes = {name: (n, '') for n, name in enumerate(common.FGI_L1C, 4)}
        iq, mat, params = (self.root / name for name in sizes)
        params.write_bytes(b'p'*6)
        args = ['--plan', 'l1c-skydel-ui', 'l1c-skydel', '--binary', sys.executable]
        with patch.dict(os.environ, GNSSCOPE_FGI_L1C=str(self.root)), patch.object(qa, 'BUILD', self.root), \
                patch.object(sys, 'platform', 'darwin'), patch.object(qa.importlib.util, 'find_spec'), \
                patch.object(common, 'FGI_L1C', sizes), patch.object(subprocess, 'run') as run:
            for n, m, code in [(4, None, 2), (4, 4, 2), (3, 5, 2), (5, 5, 1), (4, 5, 0)]:
                iq.write_bytes(b'i'*n)
                if m is not None:
                    mat.write_bytes(b'm'*m)
                with self.subTest(n=n, m=m), patch('sys.stdout', new_callable=io.StringIO) as output:
                    self.assertEqual(qa.main(args), code)
                    self.assertEqual(output.getvalue().splitlines()[-1], 'l1c-skydel-ui ' +
                                     ('not_run requires l1c-skydel' if code else 'ready'))
            run.assert_not_called()
        self.assertFalse(common.QA_ROOT.exists())

    def test_full_l2c_plan_requires_external_fixtures_only(self):
        with patch.object(sys, 'platform', 'darwin'), patch.object(Path, 'is_file', return_value=True), \
                patch.object(Path, 'exists', return_value=False), patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(['--plan', 'l2c-full', '--binary', sys.executable,
                                     '--l2c-core', sys.executable]), 0)
            for check in qa.GROUPS['l2c-full']:
                self.assertIn(check + ' ready', output.getvalue())

    def test_unsupported_platform_is_not_run(self):
        with patch.object(sys, 'platform', 'linux'):
            check = qa.Check(('unused',), mac=True)
            self.assertEqual(qa.prerequisites('test', check), ('not_run', ['requires macOS']))

    def test_receiver_preflight_requires_all_companions(self):
        cttc = self.root / 'capture.dat'
        cttc.touch()
        pairs = (self.root / 'five', self.root / 'GPS_L2C_STATIC_200S_10P23MSPS_IQ8',
                 self.root / 'GPS_L5_STATIC_200S_30P69MSPS_IQ8')
        for base in pairs:
            for suffix in ('.dat', '.LS4'):
                base.with_suffix(suffix).touch()
        env = dict(GNSSCOPE_L1_DYNAMIC=str(self.root), GNSSCOPE_LS4_L1=str(pairs[0].with_suffix('.LS4')),
                   GNSSCOPE_LS4_DIR=str(self.root), GNSSCOPE_CTTC_IQ=str(cttc))
        args = ['--plan', 'rust-workspace', 'cttc', 'l1-dynamic', 'ls4']
        with patch.dict(os.environ, env), patch.object(qa.shutil, 'which', return_value='cargo'), \
                patch('sys.stdout', new_callable=io.StringIO) as output, patch.object(subprocess, 'run') as run:
            self.assertEqual(qa.main(args), 2)
            for name in ('capture.nmea', 'brdc0940.13n', 'circle.csv', 'five.csv', 'five.ini', '30P69MSPS_IQ8.ini'):
                self.assertIn(name, output.getvalue())
            for name in ('brdc0940.13n', 'circle.csv', 'five.csv'):
                (self.root / name).touch()
            for base in pairs:
                base.with_suffix('.INI').touch()
            self.assertEqual(qa.main(['--plan', 'cttc', 'ls4', 'l1-dynamic']), 0)
            self.assertEqual(qa.main(['--plan', 'rust-workspace']), 2)
            cttc.with_suffix('.nmea').touch()
            self.assertEqual(qa.main(args), 0)
            run.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_packed_ini_is_unambiguous_and_keeps_its_spelling(self):
        files = tuple(self.root / ('five' + s) for s in ('.LS4', '.dat', '.ini'))
        ini = self.root / 'five.INI'
        check = qa.Check((), files)
        with patch.object(Path, 'iterdir', return_value=iter([ini])):
            self.assertEqual(str(qa.packed_inputs(check).files[2]), str(ini))
        with patch.object(Path, 'iterdir', return_value=iter([ini, files[2]])), self.assertRaisesRegex(ValueError, 'Ambiguous'):
            qa.packed_inputs(check)

    def test_s4_uses_fresh_core_outputs_or_requests_saved_files(self):
        with patch.object(Path, 'is_file', return_value=True), patch.object(qa.importlib.util, 'find_spec'), \
                patch('sys.stdout', new_callable=io.StringIO) as output:
            self.assertEqual(qa.main(['--plan', 's4', 'l2c-core', '--l2c-core', sys.executable]), 0)
            self.assertEqual(output.getvalue().splitlines(), ['l2c-core ready', 's4 ready'])
            self.assertEqual(qa.main(['--plan', 's4']), 2)
            self.assertIn('s4 missing --epochs --obs', output.getvalue())

    def test_s4_rejects_incomplete_comparisons(self):
        counts = dict(frames_matched=64, reference_frames=64, compared_ranges=2672, measurement_rows=2672,
                      closure_fixes=334, exported_fixes=334, compared_used=2672, used_rows=2672)
        log = self.root / 'summary.json'
        check = qa.Check((), summary='s4')
        for key in ('frames_matched', 'compared_ranges', 'closure_fixes', 'compared_used'):
            with patch.dict(counts, {key: 0}):
                log.write_text(json.dumps(dict(status='PASS', errors={}, coverage=counts)))
                with self.assertRaisesRegex(ValueError, key):
                    qa.check_result(check, self.root, log)
        log.write_text(json.dumps(dict(status='PASS', errors={}, coverage=counts)))
        self.assertEqual(qa.check_result(check, self.root, log)['closure_fixes'], 334)

    def test_assertions_required(self):
        for name in ('qa.py', 'check-rune-workbench.py', 'check-replay-interaction.py', 'check-l2c-interaction.py'):
            with self.subTest(script=name):
                result = subprocess.run([sys.executable, '-O', '-B', qa.SCRIPTS / name], capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b'assertions', result.stderr)

    def launch(self, checks, *flags):
        with patch.object(qa, 'catalog', return_value=checks), patch('builtins.print'):
            code = qa.main([*checks, '--out', str(self.out), *flags])
        return code, json.loads((self.out / 'summary.json').read_bytes())

    def test_success_isolated_from_parent_and_versioned(self):
        cmd = (*qa.PYTHON, '-c', 'import os; print(os.environ["GNSSCOPE_RUNE_LIBRARY"])')
        with patch.dict(os.environ, GNSSCOPE_RUNE_LIBRARY='personal.sqlite3'):
            code, report = self.launch({'test': qa.Check(cmd)}, '--expect-version', '1.0.1-rc.1')
        self.assertEqual(code, 0)
        self.assertTrue(report['passed'])
        self.assertEqual(report['version_source'], 'explicit')
        self.assertEqual(report['results']['test']['status'], 'passed')
        self.assertEqual((self.out / 'test.log').read_text(encoding='utf-8').strip(), str(self.out / 'test.sqlite3'))

    def test_failure_takes_precedence_over_missing_and_blocks_dependents(self):
        ok = (*qa.PYTHON, '-c', 'pass')
        code, report = self.launch(dict(missing=qa.Check(ok, (self.root / 'absent',)),
                                        error=qa.Check((*qa.PYTHON, '-c', 'raise SystemExit(7)')),
                                        blocked=qa.Check(ok, dependencies=('error',)), other=qa.Check(ok)))
        self.assertEqual(code, 1)
        self.assertFalse(report['passed'])
        self.assertEqual([r['status'] for r in report['results'].values()], ['missing', 'failed', 'not_run', 'passed'])
        self.assertEqual(report['results']['error']['exit_code'], 7)
        self.assertFalse((self.out / 'blocked.log').exists())

    def test_fail_fast_and_missing_inputs(self):
        code, report = self.launch(dict(one=qa.Check(('unused',), (self.root / 'missing',)),
                                        two=qa.Check(('unused',))), '--fail-fast')
        self.assertEqual(code, 2)
        self.assertEqual(report['results']['one']['status'], 'missing')
        self.assertEqual(report['results']['two']['status'], 'not_run')
        self.assertEqual(report['results']['two']['details'], ['--fail-fast', 'one'])

    def test_no_false_success_from_incomplete_child(self):
        for data in ([], {}, {'passed': []}, {'passed': True, 'complete': False}, {'passed': True, 'error': 'x'},
                     {'passed': ['one'], 'skipped': ['two']}, {'passed': True, 'failures': {'case': 'x'}}):
            with self.subTest(data=data), self.assertRaises(ValueError):
                log = self.root / 'summary.json'
                log.write_text(json.dumps(data))
                qa.check_result(qa.Check((), summary='json'), self.root, log)

    def test_l2c_requires_sigma_and_negative_controls(self):
        log = self.root / 'comparison.log'
        check = qa.Check((), summary='stdout')
        data = dict(passed=True, sigma_compared=True, negative_tests_rejected=['malformed row'],
                    epochs=549, rows=4392, exact_fields=48, comparisons=210816)
        log.write_text(json.dumps(data))
        self.assertEqual(qa.check_result(check, self.root, log)['negative_tests'], 1)
        for key in ('sigma_compared', 'negative_tests_rejected', 'epochs', 'rows', 'comparisons'):
            log.write_text(json.dumps(dict(data, **{key: False})))
            with self.assertRaises(ValueError):
                qa.check_result(check, self.root, log)

    def test_render_requires_summary_and_each_capture(self):
        log = self.root / 'render.log'
        (self.root / 'demo.tree.json').write_text('{}')
        image = self.root / 'demo.png'
        image.write_bytes(b'pixels')
        for name, text in [('native', '1 native rendering checks passed'),
                           ('smoke', 'demo: 540x520 at 2x in 0.20s\nGNSScope release smoke passed.')]:
            check = qa.Check((), summary=name)
            log.write_text('')
            with self.assertRaises(ValueError):
                qa.check_result(check, self.root, log)
            log.write_text(text)
            qa.check_result(check, self.root, log)
            image.write_bytes(b'')
            with self.assertRaises(ValueError):
                qa.check_result(check, self.root, log)
            image.write_bytes(b'pixels')

    def test_partial_long_export_and_stream_evidence_fails(self):
        for kind, data in [('long', {'1800': {}, '7200': {}}), ('stream', dict(status='PASS_INITIAL', runs=[]))]:
            log = self.root / 'report.json'
            log.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                qa.check_result(qa.Check((), summary=kind), self.root, log)

    def test_zero_exit_without_evidence_fails(self):
        check = qa.Check((*qa.PYTHON, '-c', 'pass'), summary='json')
        code, report = self.launch({'empty': check})
        self.assertEqual(code, 1)
        self.assertEqual(report['results']['empty']['exit_code'], 0)
        self.assertEqual(report['results']['empty']['status'], 'failed')

    def test_skip_inside_successful_rust_run_fails(self):
        log = self.root / 'cargo.log'
        check = qa.Check((), summary='recorded')
        success = 'test result: ok. 4 passed; 0 failed; 0 ignored'
        log.write_text(success)
        qa.check_result(check, self.root, log)
        for text in (success + '\nSKIP: missing data', success.replace('4 passed', '0 passed')):
            log.write_text(text)
            with self.assertRaises(ValueError):
                qa.check_result(check, self.root, log)

    def test_test_counts_exclude_ignored_and_skipped_cases(self):
        log = self.root / 'tests.log'
        cargo = qa.Check((), summary='cargo')
        python = qa.Check((), summary='unittest')
        log.write_text('test result: ok. 2 passed; 0 failed; 1 ignored\ntest result: ok. 4 passed; 0 failed; 5 ignored\n')
        self.assertEqual(qa.check_result(cargo, self.root, log), dict(passed=6, ignored=6))
        log.write_text('Ran 7 tests in 0.123s\n\nOK (skipped=1)\n')
        self.assertEqual(qa.check_result(python, self.root, log), dict(passed=6, skipped=1))
        for check, text in [(cargo, 'done'), (python, 'OK'), (python, 'Ran 0 tests in 0.0s\n\nOK\n'),
                            (python, 'Ran 1 test in 0.001s\n\nOK (skipped=1)\n')]:
            log.write_text(text)
            with self.assertRaises(ValueError):
                qa.check_result(check, self.root, log)


if __name__ == '__main__':
    unittest.main()
