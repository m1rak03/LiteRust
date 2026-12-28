"""Portable tests for the runner boundary. These do NOT execute Win32."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import Mock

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
