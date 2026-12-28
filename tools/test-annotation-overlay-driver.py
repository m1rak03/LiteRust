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


if __name__ == '__main__':
    unittest.main()
