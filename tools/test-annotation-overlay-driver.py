"""Portable tests for the runner boundary. These do NOT execute Win32."""
import importlib.util
from contextlib import redirect_stderr
from io import StringIO
import queue
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

src = Path(__file__).with_name('annotation-overlay-driver.py')
spec = importlib.util.spec_from_file_location('overlay_driver', src) if src.exists() else None
driver = importlib.util.module_from_spec(spec) if spec else None
if spec:
    spec.loader.exec_module(driver)


class DriverContract(unittest.TestCase):
    def test_only_disposable_github_hosted_windows_has_input(self):
        self.assertIsNotNone(driver, "Missing dedicated native fixture gate")
        env = dict(GITHUB_ACTIONS='true', RUNNER_OS='Windows', RUNNER_ENVIRONMENT='github-hosted')
        self.assertTrue(driver.hosted(env, 'win32'))
        for change in [{'GITHUB_ACTIONS':'false'}, {'RUNNER_OS':'Linux'}, {'RUNNER_ENVIRONMENT':'self-hosted'}]:
            self.assertFalse(driver.hosted(env | change, 'win32'))
        self.assertFalse(driver.hosted(env, 'linux'))

    def test_blue_background_must_actually_change_to_nonblue_card(self):
        self.assertIsNotNone(driver, "Missing native painted-surface evidence check")
        self.assertTrue(driver.painted(0x733e16, 0xf0f0f0))
        for a,b in [(0x733e16,0x733e16),(0x733e16,0x754016),(0x222222,0xf0f0f0),
                    (0xffffffff,0xffffff),(0x733e16,0xffffffff)]:
            self.assertFalse(driver.painted(a,b), (a,b))

    def test_only_four_ascii_virtual_keys_no_modifiers(self):
        self.assertIsNotNone(driver, "Missing bounded keyboard challenge")
        self.assertEqual(driver.digits("2067"), [50,48,54,55])
        for s in ("", "56", "00000", "１２３４", "5+E0", "1\n23", "011A"):
            with self.assertRaises(ValueError):
                driver.digits(s)


    def test_startup_protocol_reports_timeout_and_eof_without_guessing_readiness(self):
        proc = Mock()
        proc.poll.return_value = None
        lines = queue.Queue()
        with self.assertRaisesRegex(RuntimeError, 'READY.*timeout.*running'):
            driver.expect(lines, proc, 'READY', r'READY ([0-9]+) ([0-9]+)', timeout=0)
        proc.poll.return_value = 2
        lines.put(None)
        with self.assertRaisesRegex(RuntimeError, 'READY.*EOF.*2'):
            driver.expect(lines, proc, 'READY', r'READY ([0-9]+) ([0-9]+)', timeout=0)
        lines.put('READY 11 22')
        self.assertEqual(driver.expect(lines, proc, 'READY', r'READY ([0-9]+) ([0-9]+)', timeout=0), ('11', '22'))

    def test_cleanup_failure_never_masks_primary_or_turns_failure_into_success(self):
        cleanup = Mock(side_effect=PermissionError('locked'))
        diagnostics = StringIO()
        with redirect_stderr(diagnostics):
            with self.assertRaisesRegex(RuntimeError, 'primary READY timeout'):
                with driver.preserve_primary(cleanup, 'profile'):
                    raise RuntimeError('primary READY timeout')
        cleanup.assert_called_once()
        self.assertIn('profile', diagnostics.getvalue())
        self.assertIn('PermissionError', diagnostics.getvalue())
        with self.assertRaises(PermissionError):
            with driver.preserve_primary(cleanup, 'profile'):
                pass

    def test_driver_never_enters_desktop_when_ready_is_missing_even_if_cleanup_fails(self):
        exe = Path('synthetic-fixture.exe')
        proc = Mock()
        proc.poll.return_value = None
        proc.stdout = StringIO('')
        diagnostics = StringIO()
        lines = Mock()
        lines.get.side_effect = queue.Empty
        # The legacy directory context also throws on exit; both versions
        # receive the same primary timeout and locked-profile failure.
        class LockedTemp:
            def __enter__(self):
                return 'temporary-profile'
            def __exit__(self, *_):
                raise PermissionError('locked')
        with (patch.object(driver, 'hosted', return_value=True),
              patch.object(Path, 'resolve', return_value=exe),
              patch.object(driver.tempfile, 'mkdtemp', return_value='temporary-profile'),
              patch.object(driver.tempfile, 'TemporaryDirectory', return_value=LockedTemp()),
              patch.object(driver.subprocess, 'Popen', return_value=proc),
              patch.object(driver.queue, 'Queue', return_value=lines),
              patch.object(driver.threading, 'Thread'),
              patch.object(driver, 'Desktop') as desktop,
              patch.object(driver, 'cleanup_profile', side_effect=PermissionError('locked'), create=True),
              redirect_stderr(diagnostics)):
            with self.assertRaisesRegex(RuntimeError, 'READY: timeout'):
                driver.drive(exe)
        desktop.assert_not_called()
        lines.get.assert_called_once_with(timeout=20)
        proc.kill.assert_called_once()
        proc.wait.assert_called_once_with(timeout=10)
        self.assertTrue(proc.stdout.closed)
        self.assertIn('primary failure retained', diagnostics.getvalue())

    def test_profile_cleanup_waits_only_for_exact_disposable_root(self):
        with (patch.object(driver.shutil, 'rmtree', side_effect=[PermissionError('locked'), None]) as remove,
              patch.object(driver.time, 'monotonic', side_effect=[10, 11]),
              patch.object(driver.time, 'sleep') as pause,
              patch.object(Path, 'exists', return_value=True)):
            driver.cleanup_profile('temporary-profile')
        self.assertEqual([a.args for a in remove.call_args_list], [('temporary-profile',)] * 2)
        pause.assert_called_once_with(.05)
        with (patch.object(driver.shutil, 'rmtree', side_effect=PermissionError('locked')) as remove,
              patch.object(driver.time, 'monotonic', side_effect=[10, 13]),
              patch.object(driver.time, 'sleep') as pause,
              patch.object(Path, 'exists', return_value=True)):
            with self.assertRaises(PermissionError):
                driver.cleanup_profile('temporary-profile')
        remove.assert_called_once_with('temporary-profile')
        pause.assert_not_called()

    def test_guard_loss_aborts_before_dispatch_and_partial_input_is_never_retried(self):
        d = object.__new__(driver.Desktop)
        d.u = Mock()
        d.u.GetAsyncKeyState.return_value = 0
        d.guard = Mock(side_effect=[123,RuntimeError('lost')])
        with self.assertRaisesRegex(RuntimeError, 'lost'):
            d.number(53)
        d.u.SendInput.assert_not_called()
        d.guard = Mock(return_value=123)
        d.u.GetAsyncKeyState.side_effect = lambda vk: -32768 if vk == 0x11 else 0
        with self.assertRaisesRegex(RuntimeError, 'modifier'):
            d.number(53)
        d.u.SendInput.assert_not_called()
        d.u.GetAsyncKeyState.side_effect = None
        d.u.SendInput.return_value = 1
        with self.assertRaisesRegex(RuntimeError, 'Incomplete'):
            d.number(53)
        d.u.SendInput.assert_called_once()


    def test_gui_sample_reports_first_failed_condition_without_input_or_resampling(self):
        # Fake the OS boundary only. Exercise the real digit, both guard calls,
        # and (on allowed cases only) the synthetic SendInput endpoint.
        cases = [
            ({'unavailable': True}, 'gui-info-unavailable'),
            ({'active': 999, 'capture': 11}, 'active-window-mismatch'),
            ({'focus': 0}, 'focus-missing'),
            ({'focus': 999}, 'focus-outside'),
            ({'capture': 11, 'menu': 12}, 'capture-active/outside-page'),
            ({'capture': 201}, 'capture-active/bound-focus'),
            ({'capture': 200}, 'capture-active/page-parent'),
            ({'capture': 202}, 'capture-active/page-descendant'),
            ({'menu': 12, 'move': 13}, 'menu-active'),
            ({'move': 13}, 'move-active'),
        ] + [({'flags': bit}, 'gui-mode-active') for bit in (2, 4, 8, 16)]
        cases += [({'flags': allowed}, None) for allowed in (0, 1, 0x20, 0x21)]
        for sample_at in (1, 2):
            for override, reason in cases:
                with self.subTest(sample_at=sample_at, override=override):
                    d = object.__new__(driver.Desktop)
                    d.root, d.parent, d.focus, d.card = 100, 200, 201, None
                    d.proc = Mock()
                    d.proc.poll.return_value = None
                    d.owned = lambda h: h in (100, 200)
                    d.u = Mock(spec_set=('GetParent', 'GetAncestor', 'IsWindowVisible',
                        'IsIconic', 'GetForegroundWindow', 'IsChild', 'GetGUIThreadInfo',
                        'GetAsyncKeyState', 'SendInput'))
                    d.u.GetParent.return_value = d.u.GetAncestor.return_value = d.root
                    d.u.GetForegroundWindow.return_value = d.root
                    d.u.IsWindowVisible.return_value = True
                    d.u.IsIconic.return_value = False
                    d.u.IsChild.side_effect = lambda parent, h: parent == 200 and h in (201, 202)
                    d.u.GetAsyncKeyState.return_value = 0
                    d.u.SendInput.return_value = 2
                    def read_gui(thread, out):
                        self.assertEqual(thread, 0)
                        sample = driver.c.cast(out, driver.c.POINTER(driver.Gui)).contents
                        self.assertEqual(sample.size, driver.c.sizeof(driver.Gui))
                        sample.active, sample.focus = d.root, d.focus
                        if d.u.GetGUIThreadInfo.call_count == sample_at:
                            if override.get('unavailable'):
                                return False
                            for key, value in override.items():
                                setattr(sample, key, value)
                        return True
                    d.u.GetGUIThreadInfo.side_effect = read_gui
                    if reason is None:
                        d.number(53)
                        d.u.SendInput.assert_called_once()
                        self.assertEqual(d.u.GetGUIThreadInfo.call_count, 2)
                    else:
                        with self.assertRaises(RuntimeError) as caught:
                            d.number(53)
                        self.assertEqual(str(caught.exception), 'Page guard refused: ' + reason)
                        d.u.SendInput.assert_not_called()
                        self.assertEqual(d.u.GetGUIThreadInfo.call_count, sample_at)

    def test_baseline_allows_only_guarded_read_only_settling_to_exact_blue(self):
        desktop = Mock()
        stamp = ('same synthetic owner',)
        desktop.baseline_stamp.return_value = stamp
        desktop.sample.side_effect = [0xffffff, 0x000000, 0x733e16]
        elapsed = [0.]
        def pause(seconds):
            elapsed[0] += seconds
        with (patch.object(driver.time, 'monotonic', side_effect=lambda: elapsed[0]),
              patch.object(driver.time, 'sleep', side_effect=pause) as sleep):
            before, verified = driver.wait_baseline(desktop)
        self.assertEqual((before, verified), (0x733e16, stamp))
        self.assertEqual(desktop.sample.call_count, 3)
        self.assertGreaterEqual(desktop.baseline_stamp.call_count, 7)
        self.assertEqual(sleep.call_count, 2)
        desktop.click.assert_not_called()
        desktop.send.assert_not_called()

    def test_baseline_rejects_drift_or_invalid_pixel_without_retry_or_input(self):
        stamp = ('owner A',)
        desktop = Mock()
        desktop.baseline_stamp.side_effect = [stamp, stamp, ('owner B',)]
        desktop.sample.return_value = 0x733e16
        with patch.object(driver.time, 'sleep') as sleep:
            with self.assertRaisesRegex(RuntimeError, 'Baseline.*changed'):
                driver.wait_baseline(desktop)
        desktop.sample.assert_called_once()
        sleep.assert_not_called()
        desktop.click.assert_not_called()
        desktop = Mock()
        desktop.baseline_stamp.return_value = stamp
        desktop.sample.return_value = 0xffffffff
        with patch.object(driver.time, 'sleep') as sleep:
            with self.assertRaisesRegex(RuntimeError, 'Baseline.*invalid'):
                driver.wait_baseline(desktop)
        desktop.sample.assert_called_once()
        sleep.assert_not_called()
        desktop.click.assert_not_called()

    def test_baseline_nonblue_never_bypasses_finite_deadline(self):
        desktop = Mock()
        desktop.baseline_stamp.return_value = ('same',)
        desktop.sample.return_value = 0x733f16  # Almost blue is NOT exact.
        elapsed = [0.]
        def pause(seconds):
            self.assertGreater(seconds, 0.)
            self.assertLessEqual(seconds, .03)
            elapsed[0] += seconds
        with (patch.object(driver.time, 'monotonic', side_effect=lambda: elapsed[0]),
              patch.object(driver.time, 'sleep', side_effect=pause)):
            with self.assertRaisesRegex(RuntimeError, 'Baseline not painted.*no input sent'):
                driver.wait_baseline(desktop)
        self.assertAlmostEqual(elapsed[0], 3.)
        self.assertLessEqual(desktop.sample.call_count, 101)
        desktop.click.assert_not_called()
        desktop.send.assert_not_called()

    def test_baseline_refuses_late_exact_blue_and_propagates_owner_loss(self):
        d = Mock()
        d.baseline_stamp.return_value = ('same',)
        elapsed = [0.]
        def late():
            elapsed[0] = 3.01
            return 0x733e16
        d.sample.side_effect = late
        with (patch.object(driver.time, 'monotonic', side_effect=lambda: elapsed[0]),
              patch.object(driver.time, 'sleep') as sleep):
            with self.assertRaisesRegex(RuntimeError, 'Baseline not painted.*no input sent'):
                driver.wait_baseline(d)
        d.sample.assert_called_once()
        sleep.assert_not_called()
        d.click.assert_not_called()

        d = Mock()
        d.baseline_stamp.side_effect = [('same',), RuntimeError('Lost exact visible foreground owner')]
        with patch.object(driver.time, 'sleep') as sleep:
            with self.assertRaisesRegex(RuntimeError, 'Lost exact visible'):
                driver.wait_baseline(d)
        d.sample.assert_not_called()
        sleep.assert_not_called()
        d.click.assert_not_called()

    def test_desktop_drive_never_dispatches_when_exact_baseline_absent(self):
        exe = Path('synthetic-fixture.exe')
        proc = Mock()
        proc.poll.return_value = None
        proc.stdout = StringIO('')
        lines = queue.Queue()
        lines.put('READY 11 22')
        d = Mock()
        with (patch.object(driver, 'hosted', return_value=True),
              patch.object(Path, 'resolve', return_value=exe),
              patch.object(driver.tempfile, 'mkdtemp', return_value='temporary-profile'),
              patch.object(driver.subprocess, 'Popen', return_value=proc),
              patch.object(driver.queue, 'Queue', return_value=lines),
              patch.object(driver.threading, 'Thread'),
              patch.object(driver, 'Desktop', return_value=d),
              patch.object(driver, 'cleanup_profile'),
              patch.object(driver, 'wait_baseline', create=True, side_effect=RuntimeError('Baseline not painted; no input sent'))):
            with self.assertRaisesRegex(RuntimeError, 'Baseline not painted'):
                driver.drive(exe)
        d.click.assert_not_called()
        d.send.assert_not_called()
        proc.kill.assert_called_once()

    def test_click_refuses_changed_baseline_before_any_cursor_or_input(self):
        d = object.__new__(driver.Desktop)
        d.u = Mock()
        d.baseline_stamp = Mock(return_value=('moved',))
        d.sample = Mock(return_value=0x733e16)
        d.send = Mock()
        with self.assertRaisesRegex(RuntimeError, 'Baseline.*changed'):
            d.click(('original',))
        d.u.SetCursorPos.assert_not_called()
        d.send.assert_not_called()


if __name__ == '__main__':
    unittest.main()
