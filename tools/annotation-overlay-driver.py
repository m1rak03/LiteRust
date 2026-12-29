"""OS-routed input only on a disposable GitHub-hosted x64 Windows desktop.

Not a production browser test. Never activate another window, restore focus,
install hooks, use CDP input, or retry a failed input. No screenshots: sample
one pixel at a fixed point of the synthetic, foreground-owned fixture.
"""
from contextlib import contextmanager
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time


def hosted(env, platform):
    return (platform == 'win32' and env.get('GITHUB_ACTIONS') == 'true'
            and env.get('RUNNER_ENVIRONMENT') == 'github-hosted'
            and env.get('RUNNER_OS') == 'Windows')


def digits(s):
    if not re.fullmatch(r'[0-9]{4}', s, re.ASCII):
        raise ValueError('Invalid synthetic key challenge')
    return list(s.encode('ascii'))


def painted(before, after):
    # COLORREF order is 0x00bbggrr. Background is the fixture CSS #163e73.
    if before != 0x733e16 or not 0 <= after <= 0xffffff:
        return False
    return max(abs(((before >> i) & 255) - ((after >> i) & 255)) for i in (0,8,16)) >= 48


def check(condition, why):
    if not condition:
        raise RuntimeError(why)


# READY proves the verified local document reached its animation-frame callback,
# not that the corresponding desktop compositor frame has already presented.
# Use the same bounded compositor-only interval as the shown/cleared card gate.
def wait_baseline(desktop):
    deadline = time.monotonic() + 3
    stamp = desktop.baseline_stamp()
    attempts, last = 0, 'not sampled'
    while True:
        check(time.monotonic() < deadline,
              f'Baseline not painted as the fixture; no input sent ({attempts} guarded reads; {last})')
        check(desktop.baseline_stamp() == stamp,
              'Baseline owner, focus or geometry changed; no input sent')
        color = desktop.sample()
        check(desktop.baseline_stamp() == stamp,
              'Baseline owner, focus or geometry changed; no input sent')
        check(isinstance(color, int) and 0 <= color <= 0xffffff,
              'Baseline display pixel invalid; no input sent')
        attempts += 1
        last = ('exact blue' if color == 0x733e16 else 'white' if color == 0xffffff
                else 'black' if color == 0 else 'nonblue')
        now = time.monotonic()
        check(now < deadline,
              f'Baseline not painted as the fixture; no input sent ({attempts} guarded reads; {last})')
        if color == 0x733e16:
            print(f'fixture baseline: exact blue after {attempts} guarded reads', file=sys.stderr)
            return color, stamp
        time.sleep(min(.03, deadline-now))


class Gui(c.Structure):
    _fields_ = [('size', w.DWORD), ('flags', w.DWORD)] + [
        (n, w.HWND) for n in ('active','focus','capture','menu','move','caret')] + [('rect',w.RECT)]


class Mouse(c.Structure):
    _fields_ = [('dx',w.LONG),('dy',w.LONG),('data',w.DWORD),('flags',w.DWORD),
                ('time',w.DWORD),('extra',c.c_size_t)]


class Key(c.Structure):
    _fields_ = [('vk',w.WORD),('scan',w.WORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]


class Payload(c.Union):
    _fields_ = [('mouse',Mouse),('key',Key)]


class Input(c.Structure):
    _fields_ = [('kind',w.DWORD),('payload',Payload)]


class Desktop:
    def __init__(self, process, root, parent):
        self.proc, self.root, self.parent = process,root,parent
        self.focus = self.card = None
        self.u = c.WinDLL('user32',use_last_error=True)
        self.g = c.WinDLL('gdi32',use_last_error=True)
        h, b, ptr = w.HWND, w.BOOL, c.POINTER
        api = {
            'GetWindowThreadProcessId':(w.DWORD,h,ptr(w.DWORD)), 'GetForegroundWindow':(h,),
            'GetAncestor':(h,h,w.UINT), 'GetParent':(h,h), 'IsChild':(b,h,h),
            'IsWindowVisible':(b,h), 'IsIconic':(b,h), 'GetGUIThreadInfo':(b,w.DWORD,ptr(Gui)),
            'GetWindowRect':(b,h,ptr(w.RECT)), 'WindowFromPoint':(h,w.POINT),
            'ClientToScreen':(b,h,ptr(w.POINT)), 'GetDpiForWindow':(w.UINT,h),
            'GetCursorPos':(b,ptr(w.POINT)), 'SetCursorPos':(b,c.c_int,c.c_int),
            'GetAsyncKeyState':(c.c_short,c.c_int), 'SendInput':(w.UINT,w.UINT,ptr(Input),c.c_int),
            'IsWindow':(b,h), 'PostMessageW':(b,h,w.UINT,w.WPARAM,w.LPARAM),
            'GetDC':(w.HDC,h), 'ReleaseDC':(c.c_int,h,w.HDC),
            'GetPropW':(h,h,w.LPCWSTR), 'GetClassNameW':(c.c_int,h,w.LPWSTR,c.c_int),
            'SetProcessDpiAwarenessContext':(b,c.c_void_p), 'GetThreadDpiAwarenessContext':(c.c_void_p,),
            'AreDpiAwarenessContextsEqual':(b,c.c_void_p,c.c_void_p),
        }
        for name,(ret,*args) in api.items():
            f = getattr(self.u,name)
            f.restype, f.argtypes = ret,args
        self.g.GetPixel.argtypes = [w.HDC,c.c_int,c.c_int]
        self.g.GetPixel.restype = w.DWORD
        self.u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
        check(self.u.AreDpiAwarenessContextsEqual(self.u.GetThreadDpiAwarenessContext(),c.c_void_p(-4)),
              'Cannot verify physical DPI coordinates')
        check(c.sizeof(Input) == 40 and c.sizeof(Gui) == 72, 'Expected x64 Win32 ABI')
        # Stabilize exact initial page keyboard owner before baseline polling.
        # The existing SHOWN handoff may bind the focus after the first click.
        self.focus = self.guard()
        self.dpi = self.u.GetDpiForWindow(parent)
        check(48 <= self.dpi <= 768, 'Invalid fixture DPI')

    def owned(self, hwnd):
        pid = w.DWORD()
        return hwnd and self.u.GetWindowThreadProcessId(hwnd,c.byref(pid)) and pid.value == self.proc.pid

    def under(self, hwnd):
        return hwnd and (hwnd == self.parent or self.u.IsChild(self.parent,hwnd))

    def capture_scope(self, state):
        # Failed sample only. These relation checks never admit input.
        if state.capture == state.focus:
            return 'bound-focus' if state.capture == self.focus else 'sampled-focus'
        if state.capture == self.parent:
            return 'page-parent'
        if self.u.IsChild(self.parent, state.capture):
            return 'page-descendant'
        return 'outside-page'

    def guard(self):
        u, root, parent = self.u,self.root,self.parent
        check(self.proc.poll() is None and self.owned(root) and self.owned(parent)
              and u.GetParent(parent) == root and u.GetAncestor(parent,2) == root
              and u.IsWindowVisible(parent) and not u.IsIconic(root)
              and u.GetForegroundWindow() == root, 'Lost exact visible foreground owner')
        state = Gui(size=c.sizeof(Gui))
        # One sample only. Report the first failing predicate, never window identities.
        check(u.GetGUIThreadInfo(0,c.byref(state)), 'Page guard refused: gui-info-unavailable')
        check(state.active == root, 'Page guard refused: active-window-mismatch')
        check(self.under(state.focus), 'Page guard refused: focus-outside' if state.focus
              else 'Page guard refused: focus-missing')
        if state.capture:
            raise RuntimeError('Page guard refused: capture-active/' + self.capture_scope(state))
        check(not state.menu, 'Page guard refused: menu-active')
        check(not state.move, 'Page guard refused: move-active')
        check(not (state.flags & 0x1e), 'Page guard refused: gui-mode-active')
        if self.focus is not None:
            check(state.focus == self.focus, 'Native keyboard focus changed; no further input')
        if self.card is not None:
            name = c.create_unicode_buffer(32)
            check(self.owned(self.card) and u.GetParent(self.card) == parent and u.IsWindowVisible(self.card)
                  and u.GetPropW(self.card,'LiteRustAnnotationFixtureOwner')
                  and u.GetClassNameW(self.card,name,len(name)) and name.value.lower() == 'static',
                  'Missing exact fixture-owned visible card')
        return state.focus

    def point(self, x, y):
        self.guard()
        p = w.POINT(round(x*self.dpi/96),round(y*self.dpi/96))
        check(self.u.ClientToScreen(self.parent,c.byref(p)), 'Cannot map fixture point')
        hit = self.u.WindowFromPoint(p)
        check(self.under(hit) and hit != self.card and self.u.GetAncestor(hit,2) == self.root,
              'Point no longer hits the underlying fixture WebView')
        if self.card:
            rect = w.RECT()
            check(self.u.GetWindowRect(self.card,c.byref(rect)) and
                  rect.left+2 < p.x < rect.right-2 and rect.top+2 < p.y < rect.bottom-2,
                  'Point is not strictly inside the native overlay')
        return p

    def baseline_stamp(self):
        # Read-only identity of the exact original visible native target.
        # A geometry/focus/hit change is a failure, not settling.
        check(self.card is None and self.focus is not None,
              'Baseline requires the original page with no overlay')
        focus = self.guard()
        u = self.u
        check(u.IsWindowVisible(self.root) and u.GetDpiForWindow(self.parent) == self.dpi,
              'Baseline visibility or DPI changed; no input sent')
        rects = []
        for hwnd in (self.root, self.parent):
            r = w.RECT()
            check(u.GetWindowRect(hwnd,c.byref(r)) and r.right > r.left and r.bottom > r.top,
                  'Baseline rect unavailable; no input sent')
            rects.append((r.left,r.top,r.right,r.bottom))
        p = self.point(300,150)
        hit = u.WindowFromPoint(p)
        check(self.under(hit) and u.GetAncestor(hit,2) == self.root,
              'Baseline hit changed; no input sent')
        self.guard()
        return (self.root,self.parent,focus,self.dpi,tuple(rects),p.x,p.y,hit)

    def sample(self):
        p = self.point(300,150)
        dc = self.u.GetDC(None)
        check(dc, 'No display DC for synthetic point')
        try:
            color = self.g.GetPixel(dc,p.x,p.y)
        finally:
            self.u.ReleaseDC(None,dc)
        self.point(300,150)
        return color

    def send(self, events):
        self.guard()
        for vk in (1,2,4,5,6,0x10,0x11,0x12,0x5b,0x5c):
            check(self.u.GetAsyncKeyState(vk) >= 0, 'Input or modifier already held')
        pack = (Input*len(events))(*events)
        self.guard()
        check(self.u.SendInput(len(pack),pack,c.sizeof(Input)) == len(pack),'Incomplete Win32 input; abort')

    def click(self, baseline=None):
        if baseline is not None:
            check(self.baseline_stamp() == baseline,
                  'Baseline owner, focus or geometry changed before click')
            # An exact final read is required; if it regressed, abort rather
            # than retrying readiness or sending input based on the old blue.
            check(self.sample() == 0x733e16 and self.baseline_stamp() == baseline,
                  'Baseline changed before click; no input sent')
        target = self.point(265,136)
        check(self.u.SetCursorPos(target.x,target.y),'Cannot position cursor at owned synthetic point')
        now = w.POINT()
        self.point(265,136)
        check(self.u.GetCursorPos(c.byref(now)) and (now.x,now.y)==(target.x,target.y), 'Cursor moved')
        if baseline is not None:
            check(self.baseline_stamp() == baseline,
                  'Baseline owner, focus or geometry changed before dispatch')
        self.send([Input(0,Payload(mouse=Mouse(flags=i))) for i in (2,4)])

    def number(self, vk):
        check(48 <= vk <= 57, 'Only one digit permitted')
        check(self.u.GetAsyncKeyState(vk) >= 0, 'Digit already held')
        self.send([Input(1,Payload(key=Key(vk=vk,flags=f))) for f in (0,2)])


def expect(lines, proc, phase, pattern, timeout=20):
    """A categorical, strictly ordered protocol. Never infer a missing phase."""
    try:
        line = lines.get(timeout=timeout)
    except queue.Empty as err:
        code = proc.poll()
        status = 'running' if code is None else f'exit {code}'
        raise RuntimeError(f'{phase}: timeout waiting for fixture ({status})') from err
    if line is None:
        raise RuntimeError(f'{phase}: fixture stdout EOF (exit {proc.poll()})')
    match = re.fullmatch(pattern, line, re.ASCII)
    check(match, f'{phase}: unexpected fixture message')
    return match.groups()


@contextmanager
def preserve_primary(cleanup, phase):
    # A locked disposable browser directory must not replace the actual
    # readiness/compositor/input failure. Cleanup alone can never be a PASS.
    try:
        yield
    except BaseException:
        try:
            cleanup()
        except Exception as err:
            print(f'fixture cleanup {phase}: {type(err).__name__} (primary failure retained)',
                  file=sys.stderr)
        raise
    else:
        cleanup()


def stop_process(proc):
    try:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=10)
    finally:
        proc.stdout.close()


def cleanup_profile(isolated):
    # Browser processes may briefly retain BrowserMetrics after the owner
    # exits. Only retry deletion of this exact freshly allocated temp root.
    end = time.monotonic() + 3
    while True:
        try:
            shutil.rmtree(isolated)
            return
        except (PermissionError, FileNotFoundError):
            if not Path(isolated).exists():
                return
            if time.monotonic() >= end:
                raise
            time.sleep(.05)


def drive(exe):
    check(hosted(os.environ,sys.platform), 'OS input restricted to disposable GitHub-hosted Windows')
    check(exe == Path('target/release/examples/annotation_overlay_fixture.exe').resolve(strict=True),
          'Only the example from this checkout may run')
    isolated = tempfile.mkdtemp(prefix='literust-overlay-ci-')
    with preserve_primary(lambda: cleanup_profile(isolated), 'profile'):
        proc = subprocess.Popen([str(exe),'--hosted-synthetic-window'], text=True, encoding='utf-8',
                                env=os.environ | {'TEMP':isolated,'TMP':isolated}, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE,stderr=None)
        with preserve_primary(lambda: stop_process(proc), 'process'):
            lines = queue.Queue()
            def read():
                try:
                    for s in proc.stdout:
                        lines.put(s.rstrip())
                finally:
                    lines.put(None)
            threading.Thread(target=read,daemon=True).start()
            def step(phase, pattern):
                return expect(lines, proc, phase, pattern)
            root,parent = (int(x) for x in step('READY', r'READY ([0-9]+) ([0-9]+)'))
            d = Desktop(proc,root,parent)
            before, baseline = wait_baseline(d)
            d.click(baseline)
            card, focus, challenge = step('SHOWN', r'SHOWN ([0-9]+) ([0-9]+) ([0-9]{4})')
            d.card, d.focus = int(card), int(focus)
            # No retry of an input or owner/focus loss. Allow only compositor settling.
            end = time.monotonic()+3
            while not painted(before,d.sample()):
                check(time.monotonic()<end,'Native card did not paint over the blue page')
                time.sleep(.03)
            d.click()
            step('CROSSED', r'CROSSED')
            for i,vk in enumerate(digits(challenge),1):
                d.number(vk)
                step('DIGIT '+str(i), r'DIGIT '+str(i))
            step('CLEARED', r'CLEARED')
            check(not d.u.IsWindow(d.card), 'Native card still exists')
            d.card = None
            end = time.monotonic()+3
            while d.sample() != before:
                check(time.monotonic()<end, 'Exposed page did not repaint its original blue')
                time.sleep(.03)
            d.guard()
            check(d.u.PostMessageW(d.root,0x10,0,0), 'Could not close the verified fixture')
            step('PASS', r'PASS native synthetic fixture: .*')
            check(proc.wait(timeout=5) == 0,'Native fixture did not exit successfully')
    print('PASS hosted Windows standalone: painted layer, exact owner and focus, OS mouse and four keys passed through, native child destroyed.')


if __name__ == '__main__':
    if not hosted(os.environ, sys.platform):
        raise SystemExit('UNVERIFIED: requires an explicitly dispatched disposable GitHub-hosted Windows runner')
    drive(Path('target/release/examples/annotation_overlay_fixture.exe').resolve(strict=True))
