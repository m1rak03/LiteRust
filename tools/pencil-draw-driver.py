"""Non-shipping OS-routed pencil acceptance on disposable GitHub-hosted Windows.

No hooks, focus changes, external sites or full-screen captures. Pixel samples
and fixed gestures are guarded by an exact owner, coordinate and hit-test. A
stroke is submitted as one balanced down/move/up batch, never a held global
button awaiting a later operation. No retry of input.
"""
import ctypes as c
from ctypes import wintypes as w
import importlib.util
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time

spec = importlib.util.spec_from_file_location('annotation_base', Path(__file__).with_name('annotation-overlay-driver.py'))
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)
check = base.check
BLUE = 0x733e16
INK = 0x44ddfc
FIRST = ((68, 124), (116, 100), (164, 132))
SECOND = ((190, 138), (214, 170), (270, 170))
SCRATCH = ((64, 170), (94, 186), (130, 186))


def absolute(x, extent):
    if not (2 <= extent <= 32768 and 0 <= x < extent):
        raise ValueError('Synthetic point outside primary monitor')
    return ((2*x+1)*65536)//(2*extent)


def has_moves(value):
    return value.isascii() and value.isdecimal() and 3 <= int(value) <= 256


def channel_delta(a,b):
    return max(abs(((a>>i)&255)-((b>>i)&255)) for i in (0,8,16))


BASELINE_POINTS=((92,112),(140,116),(202,154),(242,170))


class PencilDesktop(base.Desktop):
    def __init__(self, *args):
        self.canvas = None
        super().__init__(*args)
        self.u.GetSystemMetrics.argtypes = [c.c_int]
        self.u.GetSystemMetrics.restype = c.c_int
        self.u.GetWindowLongPtrW.argtypes = [w.HWND,c.c_int]
        self.u.GetWindowLongPtrW.restype = c.c_ssize_t
        self.token = None

    def guard(self):
        focus = super().guard()
        if self.canvas:
            name = c.create_unicode_buffer(64)
            token = self.u.GetPropW(self.canvas,'LiteRustPencilSurfaceOwner')
            check(self.owned(self.canvas) and self.u.GetParent(self.canvas) == self.parent
                  and self.u.IsWindowVisible(self.canvas) and token and token == self.token
                  and self.u.GetClassNameW(self.canvas,name,len(name)) and name.value == 'LiteRustPencilSurface',
                  'Exact pencil HWND, class, marker or owner changed')
        return focus

    def at(self, xy, hit_kind):
        self.guard()
        p = w.POINT(*(int(v*self.dpi/96+.5) for v in xy))
        check(self.u.ClientToScreen(self.parent,c.byref(p)), 'Cannot locate owned pencil point')
        target = self.u.WindowFromPoint(p)
        check(self.under(target) and self.u.GetAncestor(target,2) == self.root,
              'Synthetic point no longer hits the foreground fixture')
        if self.canvas:
            rect = w.RECT()
            check(self.u.GetWindowRect(self.canvas,c.byref(rect)), 'Missing pencil rectangle')
            inside = (rect.left+2 < p.x < rect.right-2 and rect.top+2 < p.y < rect.bottom-2)
            check(inside == (hit_kind != 'control'), 'Point not strictly inside its intended area')
        if hit_kind == 'draw':
            check(self.canvas and target == self.canvas, 'Drawing point does not hit exact pencil child')
        else:
            check(target != self.canvas, 'Page point did not route to the underlying page')
        return p

    def color(self, xy, kind):
        p = self.at(xy,kind)
        dc = self.u.GetDC(None)
        check(dc,'No display DC for owned synthetic pixel')
        try:
            color = self.g.GetPixel(dc,p.x,p.y)
        finally:
            self.u.ReleaseDC(None,dc)
        self.at(xy,kind)
        check(0 <= color <= 0xffffff,'Invalid compositor pixel')
        return color

    def baseline_owners(self):
        return self.root,self.parent

    def page_stamp(self):
        # A local document READY receipt does not prove desktop composition.
        # Bind all four physical probe locations and hit HWNDs; never adjust
        # a coordinate, pick a different target, or regain lost focus.
        check(self.canvas is None and self.focus is not None,'Baseline requires original page focus')
        focus=self.guard();u=self.u
        check(u.IsWindowVisible(self.root) and u.GetDpiForWindow(self.parent)==self.dpi,
              'Baseline visibility or DPI changed')
        rects=[]
        owners=self.baseline_owners()
        for hwnd in owners:
            r=w.RECT()
            check(u.GetWindowRect(hwnd,c.byref(r)) and r.right>r.left and r.bottom>r.top,
                  'Baseline geometry unavailable')
            rects.append((r.left,r.top,r.right,r.bottom))
        hits=[]
        for xy in BASELINE_POINTS:
            p=self.at(xy,'page');hit=u.WindowFromPoint(p)
            check((hit==self.parent or u.IsChild(self.parent,hit)) and u.GetAncestor(hit,2)==self.root,
                  'Baseline point no longer hits the exact page')
            hits.append((p.x,p.y,hit))
        self.guard()
        return (owners,focus,self.dpi,tuple(rects),tuple(hits))

    def click_at(self, xy, kind):
        p = self.at(xy,kind)
        check(self.u.SetCursorPos(p.x,p.y),'Cannot position cursor at owned synthetic point')
        now = w.POINT()
        self.at(xy,kind)
        check(self.u.GetCursorPos(c.byref(now)) and (p.x,p.y)==(now.x,now.y),'Cursor moved')
        self.send([base.Input(0,base.Payload(mouse=base.Mouse(flags=f))) for f in (2,4)])

    def drag(self, points, cancel=False):
        check(points in (FIRST, SECOND, SCRATCH) and cancel == (points == SCRATCH),
              'Only the fixed local three-point synthetic gestures are accepted')
        sx, sy = self.u.GetSystemMetrics(0), self.u.GetSystemMetrics(1)
        events = []
        def m(dx=0,dy=0,flags=0):
            return base.Input(0,base.Payload(mouse=base.Mouse(dx=dx,dy=dy,flags=flags)))
        for i,xy in enumerate(points):
            p = self.at(xy,'draw')
            # MOVE | ABSOLUTE | MOVE_NOCOALESCE: preserve the interior corner.
            flags = 0x0001 | 0x8000 | 0x2000
            events.append(m(absolute(p.x,sx),absolute(p.y,sy),flags))
            if i == 0:
                events.append(m(flags=0x0002)) # left down
        if cancel:
            events.extend([m(flags=0x0008),m(flags=0x0010)]) # right down/up cancels the pending path
        events.append(m(flags=0x0004)) # matching left up in same batch
        for p in points: self.at(p,'draw')
        self.send(events)

    def settle(self,label,xy,kind,predicate):
        end = time.monotonic()+4
        while True:
            value = self.color(xy,kind)
            if predicate(value): return value
            check(time.monotonic()<end,'Compositor evidence missing: '+label)
            time.sleep(.025)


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
    required=(BLUE,)*len(BASELINE_POINTS)
    kinds={BLUE:'blue',0xffffff:'white',0:'black',0x211410:'host-background'}
    while True:
        colors=frame();last=','.join(kinds.get(c,'other') for c in colors);on_time()
        if colors==required:
            # Second complete read immediately before granting the receipt; if
            # blue regresses, stop rather than retry an unstable acceptance.
            check(frame()==required,'Baseline regressed before receipt; no input sent')
            on_time();return
        time.sleep(min(.025,max(0,end-time.monotonic())))


def drive(exe):
    check(base.hosted(os.environ,sys.platform),'Requires disposable GitHub-hosted Windows')
    check(exe == Path('target/release/examples/pencil_draw_fixture.exe').resolve(strict=True),
          'Only this checkout standalone pencil example is permitted')
    isolated = tempfile.mkdtemp(prefix='literust-pencil-ci-')
    with base.preserve_primary(lambda:base.cleanup_profile(isolated),'pencil profile'):
        proc = subprocess.Popen([str(exe),'--hosted-synthetic-window'],stdout=subprocess.PIPE,stderr=None,
            text=True, encoding='utf-8', stdin=subprocess.DEVNULL, env=os.environ|{'TEMP':isolated,'TMP':isolated})
        with base.preserve_primary(lambda:base.stop_process(proc),'pencil process'):
            lines = queue.Queue()
            def reader():
                try:
                    for line in proc.stdout: lines.put(line.rstrip())
                finally: lines.put(None)
            threading.Thread(target=reader,daemon=True).start()
            def step(label,pattern): return base.expect(lines,proc,label,pattern)
            startup_deadline=time.monotonic()+20  # shared with the existing READY wait
            root,parent = (int(n) for n in step('local document readiness',r'READY (\d+) (\d+)'))
            d = PencilDesktop(proc,root,parent)
            a1, a2, b1, b2 = BASELINE_POINTS
            wait_page_baseline(d,startup_deadline)
            d.click_at((52,27),'control')
            h,focus,challenge=step('draw surface',r'SHOWN (\d+) (\d+) (\d{4})')
            d.canvas,d.focus=int(h),int(focus)
            d.token=d.u.GetPropW(d.canvas,'LiteRustPencilSurfaceOwner')
            d.guard()
            blank=d.settle('draw overlay',a1,'draw',lambda v:channel_delta(v,BLUE)>=12)
            for p in (a2,b1,b2): check(d.color(p,'draw')==blank,'Unequal unmarked drawing canvas')
            for n,points,probes in ((1,FIRST,(a1,a2)),(2,SECOND,(b1,b2))):
                d.drag(points)
                (pts,) = step('native stroke '+str(n),r'STROKE '+str(n)+r' (\d+)')
                check(has_moves(pts),'Real intermediate pencil point missing')
                for p in probes:
                    d.settle('stroke '+str(n)+' separate segments',p,'draw',lambda v:channel_delta(v,blank)>=48)
            # A bent polyline is required: the middle of its endpoint chord is blank.
            check(d.color((116,128),'draw')==blank,'Stroke collapsed to endpoint chord')
            d.drag(SCRATCH,True)
            step('cancel in progress',r'CANCEL 2')
            d.settle('cancel removes scratch',(112,186),'draw',lambda v:v==blank)
            d.click_at((140,27),'control'); step('Undo',r'UNDO 1')
            for p in (b1,b2): d.settle('undone second stroke',p,'draw',lambda v:v==blank)
            for p in (a1,a2): check(channel_delta(d.color(p,'draw'),blank)>=48,'Undo erased first stroke')
            d.click_at((228,27),'control'); step('Done',r'DONE 1')
            check(d.u.GetWindowLongPtrW(d.canvas,-16)&0x08000000 and d.u.GetWindowLongPtrW(d.canvas,-20)&0x20,
                  'Done did not keep the same HWND disabled and click-through')
            for p in (a1,a2): d.settle('solid retained passive ink',p,'passive',lambda v:v==INK)
            for p in (b1,b2): d.settle('page visible through transparent background',p,'passive',lambda v:v==BLUE)
            # Real OS click on *visible ink*, not merely on a transparent hole.
            d.click_at(a1,'passive'); step('trusted pointer into underlying page',r'CROSSED')
            for i,vk in enumerate(base.digits(challenge),1):
                d.number(vk); step('trusted page key '+str(i),r'DIGIT '+str(i))
            d.click_at((316,27),'control'); step('Dismiss',r'CLEARED')
            check(not d.u.IsWindow(d.canvas),'Pencil child still exists')
            d.canvas=None
            for p in (a1,a2): d.settle('exposed original page',p,'page',lambda v:v==BLUE)
            d.click_at((52,27),'control')
            h,focus=step('fresh second surface',r'REOPENED (\d+) (\d+)')
            d.canvas,d.focus=int(h),int(focus)
            d.token=d.u.GetPropW(d.canvas,'LiteRustPencilSurfaceOwner')
            d.guard()
            blank=d.settle('fresh drawing background',a1,'draw',lambda v:channel_delta(v,BLUE)>=12)
            check(d.color(a2,'draw')==blank,'Old ink appeared on new surface')
            d.drag(FIRST)
            (pts,)=step('fresh native stroke',r'STROKE 1 (\d+)')
            check(has_moves(pts),'Fresh stroke missing intermediate point')
            d.settle('second-instance native paint',a1,'draw',lambda v:channel_delta(v,blank)>=48)
            d.click_at((316,27),'control');step('synchronous lease revocation then destruction',r'REVOKED')
            check(not d.u.IsWindow(d.canvas),'Revoked native child survived')
            d.canvas=None
            d.settle('revoked ink removed',a1,'page',lambda v:v==BLUE)
            d.guard()
            check(d.u.PostMessageW(d.root,0x10,0,0),'Cannot close owned fixture')
            step('complete',r'PASS standalone native pencil')
            check(proc.wait(timeout=5)==0,'Pencil fixture failed after native checks')
    print('PASS hosted standalone pencil: two separate native polylines, cancellation, Undo, Done, compositor ink, click and four keys passed through, Dismiss destroyed child; fresh second surface and irreversible immediate revocation verified.')


if __name__=='__main__':
    if not base.hosted(os.environ,sys.platform): raise SystemExit('UNVERIFIED: disposable hosted Windows only')
    drive(Path('target/release/examples/pencil_draw_fixture.exe').resolve(strict=True))
