"""Local tests for isolated native storage fixture startup and readiness."""
from contextlib import contextmanager
import http.client
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest
import uuid

SCRIPT = Path(__file__).with_name("session-fixture.py")

class FixtureTests(unittest.TestCase):
    def setUp(self):
        self.sandbox = tempfile.TemporaryDirectory(prefix="literust-session-fixture-")
        self.addCleanup(self.sandbox.cleanup)
        self.root = Path(self.sandbox.name)
        self.nonce = uuid.uuid4().hex
        self.processes = []
        self.addCleanup(self.stop_processes)

    def stop_processes(self):
        for proc in self.processes:
            if proc.poll() is None:
                proc.terminate()
            proc.communicate(timeout=5)

    def start(self, root, nonce):
        proc = subprocess.Popen([sys.executable, "-u", str(SCRIPT), "serve", str(root), nonce],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.processes.append(proc)
        return proc

    def wait_ready(self, root, nonce):
        return subprocess.run([sys.executable, "-u", str(SCRIPT), "ready", str(root), nonce],
                              capture_output=True, text=True, timeout=15)

    def get(self, port, path):
        with opener(port) as conn:
            conn.request("GET", path)
            response = conn.getresponse()
            return response.status, response.read()

    def test_two_fixtures_get_distinct_owned_ports(self):
        other = self.root / ("literust-session-fixture-" + uuid.uuid4().hex)
        other.mkdir()
        alternate = uuid.uuid4().hex
        # Reserve a real local port, reproducing the fixed-port fragility of the previous harness.
        with socket.socket() as held:
            held.bind(("127.0.0.1", 0))
            held.listen()
            self.start(self.root, self.nonce)
            self.start(other, alternate)
            a = self.wait_ready(self.root, self.nonce)
            b = self.wait_ready(other, alternate)
            self.assertEqual(a.returncode, 0, a.stderr)
            self.assertEqual(b.returncode, 0, b.stderr)
            pa, pb = int(a.stdout), int(b.stdout)
            self.assertEqual(len({pa,pb,held.getsockname()[1]}), 3)
            self.assertEqual(self.get(pa, "/ready"), (200,self.nonce.encode()))
            self.assertEqual(self.get(pb, "/ready"), (200,alternate.encode()))
            self.assertIn(self.nonce.encode(),self.get(pa,"/")[1])
            self.assertEqual(self.get(pa, "/not-a-fixture")[0],404)

    def test_wrong_nonce_in_ready_file_refuses_even_a_live_listener(self):
        self.start(self.root,self.nonce)
        result = self.wait_ready(self.root,self.nonce)
        self.assertEqual(result.returncode,0,result.stderr)
        info = json.loads((self.root/"ready.json").read_text())
        wrong = uuid.uuid4().hex
        info["nonce"] = wrong
        (self.root/"ready.json").write_text(json.dumps(info))
        refused=self.wait_ready(self.root,self.nonce)
        self.assertNotEqual(refused.returncode,0)
        self.assertEqual(refused.stdout.strip(),"")
        # If metadata matches but the HTTP source does not, ownership is still unproven.
        refused_http=self.wait_ready(self.root,wrong)
        self.assertNotEqual(refused_http.returncode,0)
        self.assertEqual(refused_http.stdout.strip(),"")

    def test_fixed_port_collision_causes_old_server_start_to_fail(self):
        with socket.socket() as held:
            held.bind(("127.0.0.1",0))
            held.listen()
            proc = subprocess.run([sys.executable,"-m","http.server",str(held.getsockname()[1]),
                                   "--bind","127.0.0.1"], capture_output=True,timeout=5)
            self.assertNotEqual(proc.returncode,0)
            self.assertTrue(proc.stderr)

    def test_invalid_port_metadata_is_rejected(self):
        for port in (0,-1,65536,"37643",True):
            with self.subTest(port=port):
                (self.root/"ready.json").write_text(json.dumps({"nonce":self.nonce,"port":port}))
                result=self.wait_ready(self.root,self.nonce)
                self.assertNotEqual(result.returncode,0)
                self.assertEqual(result.stdout.strip(),"")

    def test_wrong_root_is_refused(self):
        other=self.root/"not-the-fixture"
        other.mkdir()
        proc=self.start(other,self.nonce)
        _,stderr=proc.communicate(timeout=5)
        self.assertNotEqual(proc.returncode,0,stderr)
        self.assertFalse((other/"ready.json").exists())

@contextmanager
def opener(port):
    conn=http.client.HTTPConnection("127.0.0.1",port,timeout=2)
    try:
        yield conn
    finally:
        conn.close()

if __name__=="__main__":
    unittest.main()
