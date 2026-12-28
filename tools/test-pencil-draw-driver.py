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
if __name__=='__main__': unittest.main()
