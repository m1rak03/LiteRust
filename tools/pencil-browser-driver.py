"""Hosted Windows product-path pencil gate using existing strict OS driver.

The browser uses its normal toolbar and adapter, enabled ONLY by the validated
owned workflow. This launcher owns the exact child process and temporary
profile, serves one nonce-bound synthetic document, samples its pixels and
submits fixed balanced mouse/key batches. No user desktop, global hook or site.
"""
import importlib.util
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import secrets
import stat
import subprocess
import sys
import tempfile
import threading
import time

spec=importlib.util.spec_from_file_location('pencil_standalone',Path(__file__).with_name('pencil-draw-driver.py'))
draw=importlib.util.module_from_spec(spec);spec.loader.exec_module(draw)
base=draw.base
check=base.check

HTML=Path(__file__).with_name('pencil-browser-fixture.html').read_bytes()
READINESS=frozenset(Path(__file__).with_name('pencil-readiness-categories.txt').read_text(encoding='ascii').splitlines())


DRAW_STAGES=frozenset(("begin-not-observed begin-not-dispatched accept-command create-lease bind-page-owner "
                       "attach-receiver cdp-root cdp-world cdp-binding cdp-observer cdp-metrics cdp-sample "
                       "cdp-verify confirm-lease open-draft create-child recheck-child-owner child-ready").split())
DRAW_CAUSES=frozenset(("awaiting host-unavailable host-busy host-changed host-invalid host-timeout "
                       "host-exhausted host-cleanup disabled owner-changed native-failed state-refused "
                       "storage-unavailable retired surface-geometry surface-viewport-changed surface-lease "
                       "surface-toolbar-owner surface-focus surface-window-class surface-existing-child "
                       "surface-create surface-marker surface-native-association surface-layered-attributes surface-show "
                       "surface-owner-recheck").split())

FAILURE_PHASES=frozenset(("startup baseline toggle begin-toolbar draw undo-toolbar undo done-toolbar "
                          "review save-toolbar dismiss-toolbar discard-toolbar reload-toolbar revoked finished unknown-phase").split())
FAILURE_CAUSES=frozenset(("fixture-deadline receipt-invalid receipt-scope prior-sidecar owner-changed "
                          "source-changed viewport-changed window-count child-replaced child-missing "
                          "path-count-missing path-count-unexpected command-order wrong-ack "
                          "review-child-not-destroyed reload-not-revoked stored-invalid "
                          "trace-missing invalid-readiness input-owner-changed input-rejected "
                          "final-ack-witness-missing final-ack-count-zero final-ack-count-one final-ack-count-two "
                          "final-ack-count-three final-ack-count-surplus final-ack-begin-refused final-ack-undo-refused "
                          "final-ack-done-refused final-ack-action-refused final-ack-begin-mode final-ack-undo-mode "
                          "final-ack-done-mode final-ack-action-mode final-ack-order "
                          "input-foreground-lost hit-document hit-motion hit-candidate hit-peek "
                          "hit-unavailable hit-center-occluded hit-origin-occluded hit-replaced "
                          "hit-controller hit-panel-owner hit-dock-resizing hit-dock-peek "
                          "hit-invalid hit-position-horizontal hit-position-vertical hit-position-both "
                          "hit-focus-lost callback-invalid filesystem json native-call unclassified").split())

BASELINE_POINTS=((92,112),(140,116),(202,154),(242,170))


class BrowserDesktop(draw.PencilDesktop):
    def __init__(self,proc,root,parent,toolbar):
        self.toolbar=toolbar
        super().__init__(proc,root,parent)
        self.guard()
    def under(self,hwnd):
        return super().under(hwnd) or bool(hwnd and (hwnd==self.toolbar or self.u.IsChild(self.toolbar,hwnd)))
    def capture_scope(self,state):
        scope=super().capture_scope(state)
        if scope=='outside-page':
            if state.capture==self.toolbar:return 'toolbar-parent'
            if self.u.IsChild(self.toolbar,state.capture):return 'toolbar-descendant'
            return 'outside-page-toolbar'
        return scope
    def guard(self):
        focus=super().guard()
        u=self.u
        check(self.toolbar!=self.parent and self.owned(self.toolbar) and u.GetParent(self.toolbar)==self.root
              and u.GetAncestor(self.toolbar,2)==self.root and u.IsWindowVisible(self.toolbar),'Lost owned toolbar')
        return focus
    def at(self,xy,hit_kind):
        p=super().at(xy,hit_kind)
        hit=self.u.WindowFromPoint(p)
        check(hit==self.parent or self.u.IsChild(self.parent,hit),'Point ceased to hit the exact page container')
        return p

    def page_stamp(self):
        # PENCIL_BASELINE is an identity/DOM receipt, not a presented frame.
        # Bind all four physical probe locations and hit HWNDs; never adjust
        # a coordinate, pick a different target, or regain lost focus.
        check(self.canvas is None and self.focus is not None,'Baseline requires original page focus')
        focus=self.guard();u=self.u
        check(u.IsWindowVisible(self.root) and u.GetDpiForWindow(self.parent)==self.dpi,
              'Baseline visibility or DPI changed')
        rects=[]
        for hwnd in (self.root,self.parent,self.toolbar):
            r=base.w.RECT()
            check(u.GetWindowRect(hwnd,base.c.byref(r)) and r.right>r.left and r.bottom>r.top,
                  'Baseline geometry unavailable')
            rects.append((r.left,r.top,r.right,r.bottom))
        hits=[]
        for xy in BASELINE_POINTS:
            p=self.at(xy,'page');hit=u.WindowFromPoint(p)
            check((hit==self.parent or u.IsChild(self.parent,hit)) and u.GetAncestor(hit,2)==self.root,
                  'Baseline point no longer hits the exact page')
            hits.append((p.x,p.y,hit))
        self.guard()
        return (self.root,self.parent,self.toolbar,focus,self.dpi,tuple(rects),tuple(hits))


def wait_page_baseline(desktop,deadline):
    # One budget for ALL four samples, within the original startup deadline.
    # Only presentation may settle. Never repeat input or accept a tolerance.
    end=min(deadline,time.monotonic()+3)
    last='not-sampled'
    def on_time():
        check(time.monotonic()<end,'Baseline paint deadline; no input sent; probes='+last)
    on_time();stamp=desktop.page_stamp()
    def frame():
        on_time()
        check(desktop.page_stamp()==stamp,'Baseline identity changed before samples; no input sent')
        colors=[]
        for xy in BASELINE_POINTS:
            color=desktop.color(xy,'page')
            check(isinstance(color,int) and 0<=color<=0xffffff,'Baseline invalid pixel; no input sent')
            colors.append(color)
        check(desktop.page_stamp()==stamp,'Baseline identity changed during samples; no input sent')
        return tuple(colors)
    required=(draw.BLUE,)*len(BASELINE_POINTS)
    kinds={draw.BLUE:'blue',0xffffff:'white',0:'black',0x211410:'host-background'}
    while True:
        colors=frame();last=','.join(kinds.get(c,'other') for c in colors);on_time()
        if colors==required:
            # Second complete read immediately before granting the receipt; if
            # blue regresses, stop rather than retry an unstable acceptance.
            check(frame()==required,'Baseline regressed before receipt; no input sent')
            on_time();return
        time.sleep(min(.025,max(0,end-time.monotonic())))


class Reports:
    def __init__(self,root,proc):
        self.path=Path(root)/'workflow.log';self.proc=proc;self.index=0;self.readiness='not-reported'
    def quiet(self):
        # Review awaits an owned input; a premature/repeated phase is a
        # protocol failure. Nothing is consumed by this read-only check.
        try:
            lines=self.path.read_text(encoding='utf-8').splitlines(keepends=True)
        except FileNotFoundError:
            check(self.index==0,'Review protocol log missing')
            return
        check(len(lines)>=self.index and not any(
            line.startswith(('PENCIL_', 'PASS ', 'FAIL ', 'pencil-fail:'))
            for line in lines[self.index:]),'Unexpected native pencil phase during review')
    def step(self,pattern,timeout=30,guard=None):
        end=time.monotonic()+timeout
        while time.monotonic()<end:
            if guard is not None:guard()
            if self.path.exists():
                # The native log can be observed mid-write: process complete
                # newline-terminated records only, without replaying any input.
                lines=self.path.read_text(encoding='utf-8').splitlines(keepends=True)
                while self.index<len(lines):
                    line=lines[self.index]
                    if not line.endswith('\n'):break
                    self.index+=1;line=line.rstrip('\r\n')
                    if line.startswith('pencil-fail:'):
                        m=re.fullmatch(r'pencil-fail: ([a-z-]{1,40}) ([a-z-]{1,40})',line,re.ASCII)
                        if not m or m[1] not in FAILURE_PHASES or m[2] not in FAILURE_CAUSES:
                            raise RuntimeError('Invalid fixture failure category (raw record omitted)')
                        raise RuntimeError(f'Native browser fixture failed; phase={m[1]}; cause={m[2]}; readiness={self.readiness}')
                    if line.startswith('pencil-draw-wait:'):
                        m=re.fullmatch(r'pencil-draw-wait: draw-([a-z-]{1,40}) draw-([a-z-]{1,40})',line,re.ASCII)
                        if not m or m[1] not in DRAW_STAGES or m[2] not in DRAW_CAUSES:
                            raise RuntimeError('Invalid draw readiness category (raw record omitted)')
                        self.readiness='draw-'+m[1]+'/draw-'+m[2]
                        print('Pencil readiness: '+self.readiness,flush=True)
                        continue
                    if line.startswith('pencil-wait:'):
                        category=re.fullmatch(r'pencil-wait: ([a-z][a-z0-9-]{0,63})',line,re.ASCII)
                        if not category or category.group(1) not in READINESS:raise RuntimeError('Invalid readiness category (raw record omitted)')
                        self.readiness=category.group(1)
                        print('Pencil readiness: '+self.readiness,flush=True)
                        continue
                    if line.startswith('FAIL '):raise RuntimeError('Native browser fixture failed; readiness='+self.readiness+' (raw record omitted)')
                    m=re.fullmatch(pattern,line,re.ASCII)
                    if m:
                        if guard is not None:
                            guard()
                            check(time.monotonic()<end,'Guarded review acknowledgement deadline')
                        return m.groups()
                    if line.startswith('PENCIL_') or line.startswith('PASS '):raise RuntimeError('Unexpected native pencil phase; readiness='+self.readiness)
            check(self.proc.poll() is None,'Native browser terminated before expected phase; readiness='+self.readiness)
            time.sleep(.025 if guard is None else min(.025,max(0,end-time.monotonic())))
        raise RuntimeError('Native browser fixture deadline: '+pattern+'; readiness='+self.readiness)


def receipt(root,name):
    check(name in ('baseline','draw','undo','review'),'Unknown receipt')
    final=Path(root)/f'pencil-{name}.receipt'
    staged=final.with_suffix('.receipt.pending')
    # Rust rejects a visible partial/malformed receipt immediately. Open only
    # our exclusive staging name, close all buffered data, then atomically
    # publish the complete file on the same filesystem without replacement.
    # Windows' CreateHardLink (os.link) and POSIX link both reject an existing
    # destination; neither exposes an empty destination between steps.
    f=staged.open('xb')
    created=None
    def owned(info):
        return bool(created and created.st_ino and stat.S_ISREG(info.st_mode) and os.path.samestat(created,info))
    def cleanup():
        # A failed exclusive open cannot reach this block. If file identity
        # was unavailable or changed, never delete that pathname; the outer
        # disposable profile cleanup retains responsibility for its root.
        if created is not None and created.st_ino:
            check(owned(staged.lstat()),'Pencil receipt staging owner changed')
            staged.unlink()
    with base.preserve_primary(cleanup,'pencil receipt'):
        with f:
            created=os.fstat(f.fileno())
            check(owned(created) and created.st_size==0,'Pencil receipt staging identity unavailable')
            check(f.write(b'ok\n')==3,'Pencil receipt write incomplete')
        info=staged.lstat()
        check(owned(info) and info.st_size==3,'Pencil receipt staging changed')
        os.link(staged,final)
        check(owned(final.lstat()),'Pencil receipt commit changed owner')
        with final.open('rb') as published:
            check(owned(os.fstat(published.fileno())) and published.read(4)==b'ok\n','Pencil receipt commit invalid')
        check(owned(final.lstat()),'Pencil receipt commit changed owner')


def server_for(nonce):
    hits=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            if self.path=='/'+nonce+'/pencil':
                hits.append('pencil')
                self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8')
                self.send_header('Content-Length',str(len(HTML)));self.send_header('Cache-Control','no-store');self.end_headers()
                self.wfile.write(HTML)
            else:
                if self.path!='/favicon.ico':hits.append('unexpected')
                self.send_response(404);self.end_headers()
    s=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    t=threading.Thread(target=s.serve_forever,daemon=True);t.start()
    return s,t,hits


def review_input(d,report,point):
    # The original click is balanced, but SendInput's success does NOT mean
    # the page has consumed its button-up/click. Wait for the trusted owned
    # document witness BEFORE the first key, under the unchanged strict gate.
    stage='before-click'
    try:
        report.quiet()
        stage='click'
        d.click_at(point,'page')
        stage='bind-focus'
        d.focus=d.guard()
        check(d.focus==d.parent or d.u.IsChild(d.parent,d.focus),'Page focus not restored after native click')
        stage='click-ack'
        report.step(r'PENCIL_CLICK',3,guard=d.guard)
        report.quiet()
        for ordinal,vk in enumerate(base.digits('8264'),1):
            stage=f'digit-{ordinal}'
            report.quiet()
            d.number(vk)
        report.quiet()
    except Exception:
        print('Pencil review input stopped: '+stage,file=sys.stderr)
        raise


def drive(exe,action):
    check(base.hosted(os.environ,sys.platform),'Requires disposable GitHub-hosted Windows')
    check(exe==Path('target/release/literust-browser.exe').resolve(strict=True),'Only built checkout browser may run')
    check(action in ('save','dismiss','revoke'),'Explicit fixture action required')
    nonce=secrets.token_hex(16)
    root=tempfile.mkdtemp(prefix=f'literust-wf-{nonce}-pencil-')
    host,thread,hits=server_for(nonce)
    try:
        with base.preserve_primary(lambda:base.cleanup_profile(root),'browser profile'):
            env={k:v for k,v in os.environ.items() if not k.upper().startswith(('WEBVIEW2_','LITERUST_')) and k.upper() not in ('LOCALAPPDATA','HTTP_PROXY','HTTPS_PROXY','ALL_PROXY')}
            env.update(LOCALAPPDATA=root,LITERUST_WF_NONCE=nonce,LITERUST_WF_PHASE='pencil',
                       LITERUST_WF_PORT=str(host.server_address[1]),LITERUST_PENCIL_TEST_ACTION=action)
            proc=subprocess.Popen([str(exe),'--session-self-test','navigation-workflows'],env=env,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            errors=[]
            def drain():
                for line in proc.stderr:
                    errors.append(line.decode('utf-8',errors='replace')[-500:])
                    if len(errors)>16:errors.pop(0)
            threading.Thread(target=drain,daemon=True).start()
            with base.preserve_primary(lambda:base.stop_process(proc),'browser process'):
                try:
                    report=Reports(root,proc)
                    baseline_deadline=time.monotonic()+40
                    hwnds=tuple(map(int,report.step(r'PENCIL_BASELINE (\d+) (\d+) (\d+)',40)))
                    d=BrowserDesktop(proc,*hwnds)
                    a1,a2,b1,b2=BASELINE_POINTS
                    wait_page_baseline(d,baseline_deadline)
                    receipt(root,'baseline')
                    (handle,)=report.step(r'PENCIL_DRAW (\d+)');d.canvas=int(handle)
                    d.token=d.u.GetPropW(d.canvas,'LiteRustPencilSurfaceOwner')
                    d.focus=d.guard()
                    blank=d.settle('active product pencil',a1,'draw',lambda v:draw.channel_delta(v,draw.BLUE)>=12)
                    for p in (a2,b1,b2):check(d.color(p,'draw')==blank,'Uneven blank active canvas')
                    for points,probes in ((draw.FIRST,(a1,a2)),(draw.SECOND,(b1,b2))):
                        d.drag(points)
                        for p in probes:d.settle('native bent segment',p,'draw',lambda v:draw.channel_delta(v,blank)>=48)
                    check(d.color((116,128),'draw')==blank,'Expected bent line, got chord')
                    d.drag(draw.SCRATCH,True)
                    d.settle('cancelled product path',(112,186),'draw',lambda v:v==blank)
                    receipt(root,'draw')
                    report.step(r'PENCIL_UNDO');d.focus=None
                    for p in (b1,b2):d.settle('second path undone',p,'draw',lambda v:v==blank)
                    for p in (a1,a2):check(draw.channel_delta(d.color(p,'draw'),blank)>=48,'First stroke erased')
                    receipt(root,'undo')
                    if action=='revoke':
                        report.step(r'PENCIL_REVOKED')
                        check(not d.u.IsWindow(d.canvas),'Native child survived same-address reload')
                    else:
                        report.step(r'PENCIL_REVIEW')
                        check(not d.u.IsWindow(d.canvas),'Done failed to destroy child before review')
                        d.canvas=None;d.focus=None
                        for p in (a1,a2):d.settle('original page restored',p,'page',lambda v:v==draw.BLUE)
                        # Real page input at previous ink pixel, not CDP coordinates.
                        review_input(d,report,a1)
                        receipt(root,'review')
                    report.step(r'PASS pencil',40)
                    check(proc.wait(timeout=5)==0,'Native browser fixture failed after report')
                    check(hits==(['pencil','pencil'] if action=='revoke' else ['pencil']),'Unexpected owned HTTP request')
                except BaseException:
                    print(f'Owned browser diagnostics: stderr_tail_lines={len(errors)}; owned_documents={hits.count("pencil")}; unexpected_requests={hits.count("unexpected")}; raw stderr omitted',file=sys.stderr)
                    raise
    finally:
        host.shutdown();host.server_close();thread.join(timeout=5)
    print(f'PASS product-path pencil {action}: native paths, cancel, undo, '+('same-address reload revocation without write' if action=='revoke' else 'Done destruction, real page keys and explicit sidecar outcome'))


if __name__=='__main__':
    if not base.hosted(os.environ,sys.platform):raise SystemExit('UNVERIFIED: hosted Windows required')
    check(len(sys.argv)==2,'Expected exact checkout executable')
    exe=Path(sys.argv[1]).resolve(strict=True)
    for action in ('save','dismiss','revoke'):drive(exe,action)
