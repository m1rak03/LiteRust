"""Portable bounds/routing tests. They deliberately do not count as Windows input."""
import importlib.util, pathlib, unittest
def load(name):
    spec=importlib.util.spec_from_file_location(name, pathlib.Path(__file__).with_name(name+'.py'))
    m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
draw=load('pencil-draw-driver')
class Points(unittest.TestCase):
    def test_desktop_pixel_centers(self):
        for w in (640,1280,1920,3840):
            for x in (0,1,w//2,w-2,w-1):
                self.assertEqual(draw.absolute(x,w)*w//65536,x)
    def test_never_clamp_to_foreign_window(self):
        for x,w in ((-1,1920),(1920,1920),(10,0),(1,100000)):
            with self.assertRaises(ValueError): draw.absolute(x,w)
    def test_only_disposable_host(self):
        self.assertFalse(draw.base.hosted({},'win32'))
    def test_accepts_two_segments_only_after_first_move(self):
        self.assertTrue(draw.has_moves('3'))
        self.assertFalse(draw.has_moves('2'))
        self.assertFalse(draw.has_moves('257'))

class Gestures(unittest.TestCase):
    def desktop(self, reject=None):
        from types import SimpleNamespace
        d=object.__new__(draw.PencilDesktop); calls=[]; batches=[]
        d.u=SimpleNamespace(GetSystemMetrics=lambda i:(1920,1080)[i])
        def at(xy,kind):
            calls.append((xy,kind))
            if reject==len(calls): raise RuntimeError('owned point lost')
            return SimpleNamespace(x=xy[0]+50,y=xy[1]+10)
        d.at=at
        d.send=lambda events:batches.append([e.payload.mouse.flags for e in events])
        return d,calls,batches
    def test_drag_balanced_and_all_points_revalidated_before_atomic_batch(self):
        d,calls,batches=self.desktop();d.drag(draw.FIRST)
        self.assertEqual(calls,[(xy,'draw') for xy in draw.FIRST]*2)
        self.assertEqual(batches,[[0xa001,2,0xa001,0xa001,4]])
    def test_owned_point_loss_never_sends_a_partial_down(self):
        for i in range(1,7):
            d,_,batches=self.desktop(reject=i)
            with self.assertRaises(RuntimeError):d.drag(draw.SECOND)
            self.assertEqual(batches,[])
    def test_cancel_balances_both_buttons_and_only_fixed_path_allowed(self):
        d,_,batches=self.desktop();d.drag(draw.SCRATCH,True)
        self.assertEqual(batches[0], [0xa001,2,0xa001,0xa001,8,16,4])
        for points,cancel in ((draw.FIRST,True),(draw.SCRATCH,False),(((1,1),(2,2),(3,3)),False)):
            with self.assertRaises(RuntimeError):d.drag(points,cancel)
        self.assertEqual(len(batches),1)
class Baseline(unittest.TestCase):
    def test_standalone_stamp_binds_only_its_root_and_original_page(self):
        from unittest.mock import Mock
        d=object.__new__(draw.PencilDesktop)
        d.root,d.parent,d.focus,d.dpi,d.canvas=1,2,3,96,None
        d.guard=Mock(return_value=3);d.u=Mock()
        d.u.IsWindowVisible.return_value=True;d.u.GetDpiForWindow.return_value=96
        d.at=lambda xy,kind: draw.w.POINT(*xy)
        rects={1:(0,0,600,400),2:(0,0,580,380)}
        def rect(hwnd,out):
            r=out._obj;r.left,r.top,r.right,r.bottom=rects[hwnd];return True
        d.u.GetWindowRect.side_effect=rect
        d.u.WindowFromPoint.return_value=3
        d.u.IsChild.side_effect=lambda parent,hit:parent==2 and hit in (3,4)
        d.u.GetAncestor.return_value=1
        original=d.page_stamp()
        self.assertEqual(d.baseline_owners(),(1,2))
        d.u.WindowFromPoint.return_value=4
        self.assertNotEqual(original,d.page_stamp())
        d.u.WindowFromPoint.return_value=3;rects[2]=(8,8,588,388)
        self.assertNotEqual(original,d.page_stamp())
        d.u.WindowFromPoint.return_value=5
        with self.assertRaisesRegex(RuntimeError,'exact page'):d.page_stamp()
        d.u.SendInput.assert_not_called()
    def test_standalone_does_not_click_on_first_frame_or_retry_input(self):
        from contextlib import ExitStack
        from unittest.mock import Mock, patch
        from pathlib import Path
        exe=Path('synthetic.exe');desktop=Mock();proc=Mock()
        blue=draw.BLUE
        # Two differently incomplete frames, then one exact + one exact reread.
        frames=[[0xffffff,blue,blue,blue],[blue,blue,blue,0],[blue]*4,[blue]*4]
        desktop.color.side_effect=[v for frame in frames for v in frame]
        desktop.page_stamp.return_value=('fixed-owner',)
        class StopBeforeInput(Exception):pass
        def finished(*_):
            self.assertEqual(desktop.color.call_count,16)
            raise StopBeforeInput()
        desktop.click_at.side_effect=finished
        elapsed=[0.]
        with ExitStack() as stack:
            for obj,key,val in (
                (draw.base,'hosted',Mock(return_value=True)),(Path,'resolve',Mock(return_value=exe)),
                (draw.tempfile,'mkdtemp',Mock(return_value='synthetic')),
                (draw.subprocess,'Popen',Mock(return_value=proc)),(draw.threading,'Thread',Mock()),
                (draw.base,'expect',Mock(return_value=('12','13'))),
                (draw,'PencilDesktop',Mock(return_value=desktop)),(draw.base,'cleanup_profile',Mock()),
                (draw.base,'stop_process',Mock()),(draw.time,'monotonic',Mock(side_effect=lambda:elapsed[0])),
                (draw.time,'sleep',Mock(side_effect=lambda s:elapsed.__setitem__(0,elapsed[0]+s)))):
                stack.enter_context(patch.object(obj,key,val))
            with self.assertRaises(StopBeforeInput):draw.drive(exe)
        desktop.click_at.assert_called_once_with((52,27),'control')
        desktop.send.assert_not_called()
        self.assertEqual(elapsed[0],.05)

if __name__=='__main__': unittest.main()
