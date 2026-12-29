"""Standalone feasibility driver, not the browser. One OS wheel per owned local
fixture pane, then one on a separate owned native window. No CDP input, hooks,
background input, retries, or real sites. SendInput is synthetic OS input, not
physical HID; failure to observe Tao's raw wheel is an unproven gate, never pass.
"""
import ctypes as c
from ctypes import wintypes as w
import json, os, queue, shutil, subprocess, sys, tempfile, threading, time
from contextlib import contextmanager
from pathlib import Path

def hosted(env,platform):
    return platform=='win32' and env.get('GITHUB_ACTIONS')=='true' and env.get('RUNNER_ENVIRONMENT')=='github-hosted' and env.get('RUNNER_OS')=='Windows'

def check(ok, why):
    if not ok: raise ValueError(why)

def stage(s,name,pid):
    r=json.loads(s)
    check(type(r) is dict and set(r)=={'stage','pid','root','panes','foreign','seconds'},'Invalid stage fields')
    check(r['stage']==name and type(r['pid']) is int and r['pid']==pid and r['seconds']==6,'Wrong stage/process/deadline')
    check(type(r['panes']) is list and len(r['panes'])==2,'Invalid pair')
    handles=[r['root'],*r['panes'],r['foreign']]
    check(all(type(n) is int and 0<n<2**64 for n in handles) and len(set(handles))==4,'Invalid HWND ownership candidates')
    return r

def result(s,name):
    r=json.loads(s)
    check(type(r) is dict and set(r)=={'result','raw','rejected_raw','foreign_window_wheels','trusted','rejected_page','scroll_y'},'Invalid result fields')
    check(r['result']==name,'Out-of-order result')
    check(all(type(r[k]) is int and 0<=r[k]<=65535 for k in ('raw','rejected_raw','foreign_window_wheels')),'Invalid counters')
    check(all(type(r[k]) is list and len(r[k])==2 and all(type(i) is int and 0<=i<=65535 for i in r[k]) for k in ('trusted','rejected_page','scroll_y')),'Invalid page counters')
    if name=='baseline':
        check(r['raw']==0 and r['trusted']==[0,0] and r['scroll_y']==[0,0] and r['rejected_page']==[0,0],'Unexpected baseline')
    elif name in ('left','right'):
        left=name=='left'
        page=(r['trusted']==([1,0] if left else [1,1]) and r['rejected_page']==[0,0]
              and (r['scroll_y'][0]>0 and r['scroll_y'][1]==0 if left else min(r['scroll_y'])>0))
        # Report only what the fixture observed, not a cause or proof of hardware.
        if page and r['raw']==0 and r['rejected_raw']==0:
            raise ValueError(f'{name}: isolated page counters match; no Tao raw wheel observed')
        check(page and r['raw']==1 and r['rejected_raw']==0,f'{name.capitalize()} native/raw and page proof missing')
    elif name=='foreign':
        check(r['raw']>0 and r['raw']==r['rejected_raw'] and r['foreign_window_wheels']>0 and r['trusted']==[1,1] and min(r['scroll_y'])>0 and r['rejected_page']==[0,0],'Foreign native owner evidence missing')
    else:raise ValueError('Unknown result stage')
    return r

class Gui(c.Structure):
    _fields_=[('size',w.DWORD),('flags',w.DWORD)]+[(n,w.HWND) for n in ('active','focus','capture','menu','move','caret')]+[('rect',w.RECT)]
class Mouse(c.Structure):
    _fields_=[('dx',w.LONG),('dy',w.LONG),('data',w.DWORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]
class Key(c.Structure):
    _fields_=[('vk',w.WORD),('scan',w.WORD),('flags',w.DWORD),('time',w.DWORD),('extra',c.c_size_t)]
class Payload(c.Union):
    _fields_=[('mouse',Mouse),('key',Key)]
class Input(c.Structure):
    _fields_=[('kind',w.DWORD),('payload',Payload)]

class Desktop:
    def __init__(self,proc,record):
        self.proc,self.root,self.panes,self.foreign=proc,record['root'],record['panes'],record['foreign']
        self.u=c.WinDLL('user32',use_last_error=True)
        h,b,p=w.HWND,w.BOOL,c.POINTER
        api={'GetWindowThreadProcessId':(w.DWORD,h,p(w.DWORD)),'GetForegroundWindow':(h,),
             'GetAncestor':(h,h,w.UINT),'IsChild':(b,h,h),'IsWindowVisible':(b,h),'IsIconic':(b,h),
             'GetGUIThreadInfo':(b,w.DWORD,p(Gui)),'GetWindowRect':(b,h,p(w.RECT)),
             'WindowFromPoint':(h,w.POINT),'GetCursorPos':(b,p(w.POINT)),'SetCursorPos':(b,c.c_int,c.c_int),
             'GetAsyncKeyState':(c.c_short,c.c_int),'SendInput':(w.UINT,w.UINT,p(Input),c.c_int),
             'SetProcessDpiAwarenessContext':(b,c.c_void_p),'GetThreadDpiAwarenessContext':(c.c_void_p,),
             'AreDpiAwarenessContextsEqual':(b,c.c_void_p,c.c_void_p)}
        for n,(rest,*args) in api.items():
            f=getattr(self.u,n);f.restype=rest;f.argtypes=args
        self.u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
        check(self.u.AreDpiAwarenessContextsEqual(self.u.GetThreadDpiAwarenessContext(),c.c_void_p(-4)),'Unverified physical DPI')
        check(c.sizeof(Input)==40 and c.sizeof(Gui)==72,'Expected x64 Windows ABI')
        self.identity()
    def owner(self,h):
        pid=w.DWORD()
        return bool(h and self.u.GetWindowThreadProcessId(h,c.byref(pid)) and pid.value==self.proc.pid)
    def under(self,parent,h):
        return bool(h and (parent==h or self.u.IsChild(parent,h)))
    def identity(self):
        u=self.u
        check(self.proc.poll() is None and all(self.owner(x) for x in (self.root,*self.panes,self.foreign)),'Fixture HWND/PID changed or exited')
        check(u.GetAncestor(self.root,2)==self.root and u.GetAncestor(self.foreign,2)==self.foreign and all(u.GetAncestor(h,2)==self.root for h in self.panes),'Root/pane hierarchy changed')
    def guard(self,root,parent,focused=False):
        self.identity();u=self.u
        active=u.GetForegroundWindow()
        check(root in (self.root,self.foreign) and active in (self.root,self.foreign),'Another application owns foreground; abort')
        check(u.IsWindowVisible(parent) and not u.IsIconic(root),'Requested fixture surface hidden')
        if focused:
            state=Gui(size=c.sizeof(Gui))
            check(active==root and u.GetGUIThreadInfo(0,c.byref(state)) and state.active==root and self.under(parent,state.focus) and not (state.capture or state.menu or state.move or state.flags&0x1e),'Exact page/window focus not confirmed')
        for key in (1,2,4,5,6,0x10,0x11,0x12,0x5b,0x5c):
            check(u.GetAsyncKeyState(key)>=0,'Mouse/modifier already held; abort')
    def point(self,root,parent,focused=False):
        self.guard(root,parent,focused);u=self.u
        r=w.RECT();check(u.GetWindowRect(parent,c.byref(r)) and r.right-r.left>100 and r.bottom-r.top>100,'Missing visible fixture geometry')
        p=w.POINT((r.left+r.right)//2,(r.top+r.bottom)//2)
        hit=u.WindowFromPoint(p)
        check(self.under(parent,hit) and u.GetAncestor(hit,2)==root,'Point hits unrelated window; abort')
        return p
    def send(self,root,parent,p,events,focused=False):
        current=w.POINT();q=self.point(root,parent,focused)
        check((q.x,q.y)==(p.x,p.y) and self.u.GetCursorPos(c.byref(current)) and (current.x,current.y)==(p.x,p.y),'Cursor/geometry changed; abort')
        pack=(Input*len(events))(*events)
        check(self.u.SendInput(len(pack),pack,c.sizeof(Input))==len(pack),'Short OS input delivery; never retry')
    def wheel(self,name):
        root,parent=(self.foreign,self.foreign) if name=='foreign' else (self.root,self.panes[0 if name=='left' else 1])
        p=self.point(root,parent)
        check(self.u.SetCursorPos(p.x,p.y),'Could not position pointer within owned fixture')
        self.send(root,parent,p,[Input(0,Payload(mouse=Mouse(flags=f))) for f in (2,4)])
        # Give the one click time to settle. No focus recovery or second click.
        time.sleep(.35)
        self.send(root,parent,p,[Input(0,Payload(mouse=Mouse(data=0xffffff88,flags=0x0800)))],focused=True)

def expect(lines,proc,phase,timeout):
    try:
        line=lines.get(timeout=timeout)
    except queue.Empty as err:
        code=proc.poll();status='running' if code is None else f'exit {code}'
        raise RuntimeError(f'{phase}: timeout waiting for fixture ({status})') from err
    if line is None:raise RuntimeError(f'{phase}: fixture stdout EOF (exit {proc.poll()})')
    if len(line)>2048:raise RuntimeError(f'{phase}: oversize fixture response')
    print(line,flush=True)
    return line

@contextmanager
def preserve_primary(cleanup,phase):
    try:
        yield
    except BaseException:
        try:cleanup()
        except Exception as err:
            print(f'fixture cleanup {phase}: {type(err).__name__} (primary failure retained)',file=sys.stderr)
        raise
    else:
        cleanup()

def stop_process(proc):
    try:
        if proc.poll() is None:proc.kill();proc.wait(timeout=10)
    finally:
        proc.stdout.close()

def cleanup_profile(isolated):
    # WebView2 BrowserMetrics may still have a handle for a short time.
    # Only remove the exact fresh root, with no recursion into other roots.
    end=time.monotonic()+3
    while True:
        try:
            shutil.rmtree(isolated)
            return
        except (PermissionError,FileNotFoundError):
            if not Path(isolated).exists():return
            if time.monotonic()>=end:raise
            time.sleep(.05)

def drive(exe):
    check(hosted(os.environ,sys.platform),'Only disposable hosted Windows may dispatch test input')
    check(exe==Path('target/release/examples/heading_wheel_probe.exe').resolve(strict=True),'Only the fixed standalone fixture EXE may run')
    temp=tempfile.mkdtemp(prefix='literust-heading-wheel-ci-')
    with preserve_primary(lambda: cleanup_profile(temp),'profile'):
        proc=subprocess.Popen([str(exe),'--hosted-synthetic-window'],stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,text=True,encoding='utf-8',env=os.environ|{'TEMP':temp,'TMP':temp})
        with preserve_primary(lambda: stop_process(proc),'process'):
            lines=queue.Queue()
            def collect():
                try:
                    for line in proc.stdout:lines.put(line.strip())
                finally:
                    lines.put(None)
            threading.Thread(target=collect,daemon=True).start()
            result(expect(lines,proc,'baseline',35),'baseline')
            identity=None;previous=None
            for name in ('left','right','foreign'):
                r=stage(expect(lines,proc,name+' stage',35),name,proc.pid)
                current=(r['root'],r['panes'],r['foreign'])
                if identity is None:identity=current
                check(identity==current,'Native fixture identity changed')
                Desktop(proc,r).wheel(name)
                after=result(expect(lines,proc,name+' result',15),name)
                if previous and name=='right':
                    check(after['scroll_y'][0]==previous['scroll_y'][0],'Unexpected peer movement')
                if previous and name=='foreign':
                    check(after['scroll_y']==previous['scroll_y'],'Unrelated owner moved a pane')
                previous=after
            final=json.loads(expect(lines,proc,'final',10))
            check(final=={'pass':'native-raw-wheel-plus-isolated-root-motion-and-unrelated-owner','physical_hid_claim':False} and proc.wait(timeout=5)==0,'Exact successful fixture exit not observed')
    print('PASS synthetic OS dispatch with native Tao and isolated root observations; not hardware/touchpad certification.')

if __name__=='__main__':drive(Path('target/release/examples/heading_wheel_probe.exe').resolve(strict=True))
