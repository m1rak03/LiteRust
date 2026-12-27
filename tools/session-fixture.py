"""Disposable storage-test origin. Never binds externally or serves arbitrary files."""
import argparse
import errno
from http import client, server
import json
import os
from pathlib import Path
import re
import time

def validated_root(value):
    root = Path(value).resolve(strict=True)
    if not root.is_dir() or not root.name.startswith("literust-session-fixture-"):
        raise ValueError("Expected a disposable storage fixture directory")
    return root

def validate_nonce(value):
    if not re.fullmatch(r"[0-9a-f]{32}",value):
        raise ValueError("Invalid storage fixture nonce")
    return value

def serve(root, nonce):
    payload = nonce.encode("ascii")
    page = (b'<!doctype html><title>Session fixture</title><meta name="literust-session-fixture" content="'
            + payload + b'"><p>Synthetic storage test</p>')
    class Handler(server.BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/":
                content, mime = page, "text/html; charset=utf-8"
            elif self.path == "/ready":
                content, mime = payload, "text/plain"
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type",mime)
            self.send_header("Content-Length",str(len(content)))
            self.send_header("Cache-Control","no-store")
            self.end_headers()
            self.wfile.write(content)
    # port=0 is an atomic allocation by the OS; retain the bound server throughout all phases.
    class OwnedServer(server.ThreadingHTTPServer):
        allow_reuse_address = False
    with OwnedServer(("127.0.0.1",0),Handler) as listener:
        info = {"port":listener.server_port,"nonce":nonce}
        tmp = root/"ready.json.tmp"
        tmp.write_text(json.dumps(info),encoding="utf-8")
        os.replace(tmp,root/"ready.json")
        print("Loopback session fixture ready on port",listener.server_port,flush=True)
        listener.serve_forever()

def wait_ready(root, nonce):
    deadline = time.monotonic() + 10
    ready = root/"ready.json"
    last_read_error = None
    while time.monotonic() < deadline:
        try:
            contents = ready.read_text(encoding="utf-8")
        except FileNotFoundError:
            # The fixture publishes the file atomically; it may not exist yet.
            last_read_error = None
        except PermissionError as error:
            if error.errno != errno.EACCES:
                raise
            # Windows can briefly deny opening the just-published readiness
            # file (observed errno 13). Retry only this read, within the
            # existing deadline, without accepting unverified metadata.
            last_read_error = error
        else:
            last_read_error = None
            info = json.loads(contents)
            if info.get("nonce") != nonce:
                raise ValueError("Storage fixture readiness nonce mismatch")
            port = info.get("port")
            if type(port) is not int or not 0 < port < 65536:
                raise ValueError("Invalid storage fixture loopback port")
            conn = client.HTTPConnection("127.0.0.1",port,timeout=.5)
            try:
                conn.request("GET","/ready")
                response = conn.getresponse()
                if response.status != 200 or response.read(33) != nonce.encode("ascii"):
                    raise ValueError("Storage fixture HTTP identity mismatch")
                return port
            except (OSError,client.HTTPException):
                # Allow the already-bound owned server to begin accepting.
                pass
            finally:
                conn.close()
        time.sleep(.1)
    raise RuntimeError("Timed out waiting for owned loopback storage fixture") from last_read_error

def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("command",choices=["serve","ready"])
    cli.add_argument("root")
    cli.add_argument("nonce")
    args=cli.parse_args()
    root,nonce=validated_root(args.root),validate_nonce(args.nonce)
    if args.command=="serve":
        serve(root,nonce)
    else:
        print(wait_ready(root,nonce))

if __name__=="__main__":
    main()
