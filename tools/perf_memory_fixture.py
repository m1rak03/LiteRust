"""Owned finite WebView2 benchmark stimulus; no arbitrary input, file or URL serving."""
import argparse
import functools
import hashlib
import json
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from types import MappingProxyType

PINNED_SHA256 = 'ada5b356161386782129105bba1d0b44e56ceac0e69700d404823e47f14d86ae'
JS = b"""'use strict';
const tone = document.getElementById('tone');
let ctx, osc;
const epoch = crypto.randomUUID();
Object.defineProperty(window, 'fixtureProbe', {value: () => {
  const time = ctx && ctx.state === 'running' && ctx.getOutputTimestamp
    ? ctx.getOutputTimestamp().contextTime : null;
  return {document:document.title, epoch, tone:document.body.dataset.tone || 'off',
    output_seconds: Number.isFinite(time) ? time : null, y:window.scrollY};
}});
if (tone) {
  tone.addEventListener('click', async function(ev) {
    if (!ev.isTrusted) return;
    if (ctx) { if (osc) { osc.stop(); osc = null; } return; }
    ctx = new AudioContext();
    try {
      await ctx.resume();
      osc = ctx.createOscillator(); const gain = ctx.createGain();
      gain.gain.value = 0.007; osc.frequency.value = 220;
      osc.connect(gain); gain.connect(ctx.destination); osc.start();
      document.body.dataset.tone = 'running';
      const session = ctx;
      osc.onended = () => {session.close(); ctx = null; osc = null; document.body.dataset.tone = 'off';};
      osc.stop(ctx.currentTime + 300);
    } catch(e) { if (ctx) await ctx.close(); ctx = null; osc = null; }
  });
}
document.body.dataset.ready = document.title;
"""


@functools.lru_cache(maxsize=1)
def assets():
    files = {'/fixture.js': JS}
    for kind in ('clean', 'protected'):
        for index in range(1, 25):
            identity = f'{kind}/t{index:02}'
            control = ''
            if identity == 'protected/t03':
                control = '<button id="tone">Start / stop test tone</button>'
            elif identity == 'protected/t04':
                control = '<label>Unsaved Unicode <textarea id="draft"></textarea></label>'
            body = (f'<!doctype html><meta charset="utf-8"><title>{identity}</title>'
                    f'<body><h1>{identity}</h1>{control}'
                    + ''.join(f'<p id="anchor-{i}">Station {i}: {i*29:04}</p>' for i in range(80))
                    + '<script src="/fixture.js"></script></body>').encode()
            files['/' + identity + '.html'] = body.ljust(4096, b' ')
    return MappingProxyType(files)


def fingerprint(mapping=None):
    h = hashlib.sha256()
    for path, data in sorted((assets() if mapping is None else mapping).items()):
        h.update(path.encode('ascii') + b'\0' + len(data).to_bytes(4, 'big') + data)
    return h.hexdigest()


class Handler(BaseHTTPRequestHandler):
    server_version = 'LocalFixture'
    sys_version = ''

    def setup(self):
        super().setup()
        self.connection.settimeout(2)

    def log_message(self, *_args):
        pass  # do not store request paths or headers

    def do_GET(self):
        if self.headers.get_all('Host') != [f'127.0.0.1:{self.server.server_port}']:
            self.send_error(421)
            return
        data = assets().get(self.path)
        if data is None:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'application/javascript' if self.path.endswith('.js')
                         else 'text/html; charset=utf-8')
        self.send_header('Content-Security-Policy', "default-src 'none'; script-src 'self'; "
                         "connect-src 'none'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'")
        self.send_header('Cache-Control', 'private, max-age=3600, immutable')
        self.send_header('Referrer-Policy','no-referrer')
        self.send_header('X-Content-Type-Options','nosniff')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def server(port=0):
    if fingerprint() != PINNED_SHA256:
        raise ValueError('fixture differs from frozen contract')
    if type(port) is not int or not (port == 0 or 1024 <= port <= 65535):
        raise ValueError('expected ephemeral port or 1024..65535')
    return HTTPServer(('127.0.0.1', port), Handler)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--port', type=int, default=0)
    p.add_argument('--seconds', type=int, default=240, choices=range(1,7201), metavar='1..7200')
    args = p.parse_args()
    with server(args.port) as s:
        print(json.dumps(dict(origin=f'http://127.0.0.1:{s.server_port}',
                              fixture=fingerprint(), pages=48)), flush=True)
        s.timeout = .25
        deadline = time.monotonic() + args.seconds
        while time.monotonic() < deadline:
            s.handle_request()


if __name__ == '__main__':
    main()
