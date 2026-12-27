"""Local tests for isolated native storage fixture startup and readiness."""
from contextlib import contextmanager
import errno
import http.client
import importlib.util
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import uuid

SCRIPT = Path(__file__).with_name("session-fixture.py")
SPEC = importlib.util.spec_from_file_location("session_fixture", SCRIPT)
FIXTURE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(FIXTURE)


class TestClock:
    """Time advances only when the readiness poll sleeps, never wall time."""
    def __init__(self):
        self.now = 0
        self.sleeps = []
        self.polls = 0

    def monotonic(self):
        self.polls += 1
        if self.polls > 250:
            raise AssertionError("Readiness poll failed to terminate or sleep")
        return self.now

    def sleep(self, seconds):
        if seconds <= 0:
            raise AssertionError("Readiness poll must use a positive sleep")
        self.sleeps.append(seconds)
        self.now += seconds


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


    def test_transient_read_permission_error_recovers_only_after_owned_http_check(self):
        self.start(self.root, self.nonce)
        result = self.wait_ready(self.root, self.nonce)
        self.assertEqual(result.returncode, 0, result.stderr)
        expected_port = int(result.stdout)
        clock = TestClock()
        original_read = Path.read_text
        calls = []
        def read(path, *args, **kwargs):
            self.assertEqual(path, self.root / "ready.json")
            calls.append(path)
            if len(calls) == 1:
                raise PermissionError(errno.EACCES, "Transient fixture file sharing")
            return original_read(path, *args, **kwargs)
        with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=read):
            self.assertEqual(FIXTURE.wait_ready(self.root, self.nonce), expected_port)
        self.assertEqual(len(calls), 2)
        self.assertEqual(clock.sleeps, [.1])

    def test_persistent_read_permission_failure_times_out_with_no_http_request(self):
        ready = self.root / "ready.json"
        ready.write_text(json.dumps({"nonce": self.nonce, "port": 12345}))
        clock = TestClock()
        failure = PermissionError(errno.EACCES, "Persistent fixture file sharing")
        with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=failure) as reads, mock.patch.object(FIXTURE.client, "HTTPConnection") as connection:
            with self.assertRaisesRegex(RuntimeError, "Timed out waiting for owned loopback storage fixture") as raised:
                FIXTURE.wait_ready(self.root, self.nonce)
            self.assertIsInstance(raised.exception.__cause__, PermissionError)
        self.assertGreaterEqual(clock.now, 10)
        self.assertLess(clock.now, 10.2)
        self.assertGreater(reads.call_count, 1)
        self.assertEqual(reads.call_count, len(clock.sleeps))
        connection.assert_not_called()

    def test_missing_readiness_file_at_read_time_retries_until_published(self):
        self.start(self.root, self.nonce)
        result = self.wait_ready(self.root, self.nonce)
        self.assertEqual(result.returncode, 0, result.stderr)
        expected_port = int(result.stdout)
        data = (self.root / "ready.json").read_text(encoding="utf-8")
        clock = TestClock()
        with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=[FileNotFoundError(errno.ENOENT, "Not yet published"), data]) as reads:
            self.assertEqual(FIXTURE.wait_ready(self.root, self.nonce), expected_port)
        self.assertEqual(reads.call_count, 2)
        self.assertEqual(clock.sleeps, [.1])

    def test_invalid_metadata_after_transient_read_error_still_refuses_immediately(self):
        (self.root / "ready.json").write_text("placeholder")
        for content, reason in [
            (json.dumps({"nonce": uuid.uuid4().hex, "port": 12345}), "nonce mismatch"),
            (json.dumps({"nonce": self.nonce, "port": True}), "Invalid storage fixture loopback port"),
            ("{", "Expecting property name"),
        ]:
            with self.subTest(reason=reason):
                clock = TestClock()
                failure = PermissionError(errno.EACCES, "Transient sharing")
                with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=[failure, content]) as reads, mock.patch.object(FIXTURE.client, "HTTPConnection") as connection:
                    with self.assertRaisesRegex(ValueError, reason):
                        FIXTURE.wait_ready(self.root, self.nonce)
                    self.assertEqual(reads.call_count, 2)
                    connection.assert_not_called()
                self.assertEqual(clock.sleeps, [.1])

    def test_wrong_http_identity_after_transient_read_error_is_not_retried(self):
        self.start(self.root, self.nonce)
        result = self.wait_ready(self.root, self.nonce)
        self.assertEqual(result.returncode, 0, result.stderr)
        wrong_nonce = uuid.uuid4().hex
        wrong_metadata = json.dumps({"nonce": wrong_nonce, "port": int(result.stdout)})
        clock = TestClock()
        failure = PermissionError(errno.EACCES, "Transient sharing")
        with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=[failure, wrong_metadata]) as reads:
            with self.assertRaisesRegex(ValueError, "HTTP identity mismatch"):
                FIXTURE.wait_ready(self.root, wrong_nonce)
        self.assertEqual(reads.call_count, 2)
        self.assertEqual(clock.sleeps, [.1])

    def test_unrelated_read_errors_are_not_retried(self):
        (self.root / "ready.json").write_text("placeholder")
        for error in [PermissionError(errno.EPERM, "Operation not permitted"), OSError(errno.EIO, "Read failed")]:
            with self.subTest(error=error):
                clock = TestClock()
                with mock.patch.object(FIXTURE, "time", clock), mock.patch.object(Path, "read_text", autospec=True, side_effect=error) as reads:
                    with self.assertRaises(type(error)) as raised:
                        FIXTURE.wait_ready(self.root, self.nonce)
                    self.assertIs(raised.exception, error)
                    self.assertEqual(reads.call_count, 1)
                self.assertEqual(clock.sleeps, [])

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
