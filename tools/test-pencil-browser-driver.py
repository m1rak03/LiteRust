"""Portable admission/transport contract; never native input."""
from pathlib import Path
import importlib.util
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request

spec=importlib.util.spec_from_file_location('browser_pencil',Path(__file__).with_name('pencil-browser-driver.py'))
driver=importlib.util.module_from_spec(spec);spec.loader.exec_module(driver)

class Live:
    def poll(self):return None

class Transport(unittest.TestCase):
    def test_actual_title_contract_is_shared_with_native_begin(self):
        import re
        here=Path(__file__).resolve().parent
        actual=re.findall(rb'<title>([^<>]+)</title>',driver.HTML)
        self.assertEqual(actual,[b'Owned pencil test'])
        native=(here.parent/'src/navigation_workflow_test.rs').read_text(encoding='utf-8')
        if 'pencil_title::expected_title(&self.phase)' not in native:
            # Reproduce the old Check::Begin fall-through on exactly the
            # title served by the existing synthetic transport.
            old=re.search(r'let expected_title = match self.phase.as_str\(\) \{(.*?)\};',native,re.S)
            self.assertIsNotNone(old)
            branch=re.search(r'"pencil"\s*=>\s*"([^"]+)"',old.group(1))
            expected=(branch or re.search(r'_\s*=>\s*"([^"]+)"',old.group(1))).group(1).encode()
            self.assertEqual(expected,actual[0],'Native Check::Begin can never admit the served pencil title')
            self.fail('Title must come from the same fixed synthetic fixture')
        doc=(here/'pencil-browser-fixture.html').read_bytes()
        self.assertEqual(driver.HTML,doc)
        contract=(here.parent/'src/navigation_workflow_test/pencil_title.rs').read_text(encoding='utf-8')
        self.assertIn('tools/pencil-browser-fixture.html',contract)
    def test_exact_nonce_loopback_only(self):
        nonce='1234567890abcdef'*2
        server,thread,hits=driver.server_for(nonce)
        try:
            op=urllib.request.build_opener(urllib.request.ProxyHandler({}))
            base=f'http://127.0.0.1:{server.server_address[1]}'
            with op.open(base+'/'+nonce+'/pencil',timeout=2) as r:
                self.assertEqual(r.read(),driver.HTML)
                self.assertEqual(r.headers['Content-Type'],'text/html; charset=utf-8')
            with self.assertRaises(urllib.error.HTTPError) as error:op.open(base+'/not-owned',timeout=2)
            self.assertEqual(error.exception.code,404)
            self.assertEqual(hits,['pencil','unexpected'])
            self.assertIn(b'default-src',driver.HTML)
        finally:
            server.shutdown();server.server_close();thread.join(timeout=2)
    def test_complete_log_records_only(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log';log.write_text('PENCIL_BASE')
            report=driver.Reports(root,Live())
            def finish():
                time.sleep(.09)
                with log.open('a') as f:f.write('LINE 1 2 3\n')
            t=threading.Thread(target=finish);t.start()
            try:self.assertEqual(report.step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',2),('1','2','3'))
            finally:t.join(timeout=2)
    def test_wrong_phase_and_fail_are_not_pass(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            for line in ('PENCIL_REVIEW\n','FAIL begin\n','PASS pencil\n'):
                log.write_text(line)
                with self.assertRaises(RuntimeError):driver.Reports(root,Live()).step(r'PENCIL_DRAW (\d+)',1)
    def test_categorical_readiness_redacts_raw_failure_and_timeout(self):
        with tempfile.TemporaryDirectory() as root:
            log=Path(root)/'workflow.log'
            log.write_text('pencil-wait: startup-exact-title\nFAIL raw https://private.invalid/?key=secret\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',1)
            self.assertIn('startup-exact-title',str(result.exception))
            self.assertNotIn('private.invalid',str(result.exception))
            self.assertNotIn('secret',str(result.exception))
            log.write_text('pencil-wait: native-page-toolbar-focus\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertIn('native-page-toolbar-focus',str(result.exception))
            log.write_text('pencil-wait: malformed https://private.invalid/secret\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertNotIn('private.invalid',str(result.exception))
            log.write_text('pencil-wait: secret-key-123\n')
            with self.assertRaises(RuntimeError) as result:
                driver.Reports(root,Live()).step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',.08)
            self.assertNotIn('secret-key-123',str(result.exception))
    def test_receipts_exclusive_and_fixed_names(self):
        with tempfile.TemporaryDirectory() as root:
            driver.receipt(root,'baseline')
            self.assertEqual((Path(root)/'pencil-baseline.receipt').read_bytes(),b'ok\n')
            with self.assertRaises(FileExistsError):driver.receipt(root,'baseline')
            with self.assertRaises(RuntimeError):driver.receipt(root,'../bad')

if __name__=='__main__':unittest.main()
