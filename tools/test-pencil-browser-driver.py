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
    def test_receipts_exclusive_and_fixed_names(self):
        with tempfile.TemporaryDirectory() as root:
            driver.receipt(root,'baseline')
            self.assertEqual((Path(root)/'pencil-baseline.receipt').read_bytes(),b'ok\n')
            with self.assertRaises(FileExistsError):driver.receipt(root,'baseline')
            with self.assertRaises(RuntimeError):driver.receipt(root,'../bad')

if __name__=='__main__':unittest.main()
