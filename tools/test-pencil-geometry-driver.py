"""Independent oracle contract; mock evidence is not native runtime evidence."""
import copy
import importlib.util
import json
from pathlib import Path
import unittest
p=Path(__file__).resolve().with_name("pencil-geometry-driver.py")
spec=importlib.util.spec_from_file_location("geometry_driver",p)
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)

def fixture():
    r=[{"kind":"native","schema":1,"runtime":"158.0.8127.0","dpi":96,"zoom":1.0,"physical":[640,400],"owned":True}]
    def row(ph, label, data):
        r.append({"kind":"step","phase":ph,"label":label,"data":data})
    row("startup","frame",{"matched":True})
    row("startup","enable",{"enabled":True})
    for phase,scroll,y,points,vy,vh,ratio in m.PHASES:
        row(phase,"move",{"scroll":scroll[:],"closed":[True,True],"viewport":[640,400],"dpr":1.0,"cover":phase=="covered"})
        row(phase,"frame_before",{"matched":True})
        for label,same in points: row(phase,label,{"id":17 if same else 18,"same_frame":True})
        row(phase,"box",{"border":m.quad(y)})
        row(phase,"content",{"state":"ok","quads":[m.quad(y)]})
        row(phase,"visible",{"state":"unproven","hresult":-2147467259})
        row(phase,"frame_after",{"matched":True})
    r.append({"kind":"complete","steps":len(r)-1,"productReady":False,"frameAtomicityProven":False})
    return r

def data(r,ph,label):
    return next(x["data"] for x in r if x.get("phase")==ph and x.get("label")==label)

class Verify(unittest.TestCase):
    def test_mock_positive_is_not_product_ready(self):
        v=m.verify(fixture()); self.assertEqual(len(v["optional_unproven"]),7); self.assertFalse(v["productReady"])
    def test_optional_clip_known(self):
        r=fixture()
        for phase,_,_,_,vy,vh,ratio in m.PHASES:
            d=data(r,phase,"visible");d.clear();d.update(state="ok",quads=[m.quad(vy,vh)] if vh else [],ratio=ratio)
        self.assertEqual(m.verify(r)["optional_unproven"],[])
        data(r,"hidden","visible")["ratio"]=1
        with self.assertRaises(ValueError): m.verify(r)
    def test_optional_method_not_found_is_unproven(self):
        r=fixture(); d=data(r,"initial","visible"); d.clear();d.update(state="unproven",cdp_code=-32601)
        self.assertTrue(any(x.endswith("cdp_method_not_found") for x in m.verify(r)["optional_unproven"]))
        d["cdp_code"]=-32000
        with self.assertRaises(ValueError):m.verify(r)
    def test_geometry_types_and_identity(self):
        mutations=[
            lambda r:data(r,"inner","box")["border"].__setitem__(1,146),
            lambda r:data(r,"inner","box")["border"].__setitem__(0,float("nan")),
            lambda r:data(r,"inner","outside_top").update(id=17),
            lambda r:data(r,"hidden","hidden_mid").update(id=17),
            lambda r:data(r,"covered","target").update(id=18),
            lambda r:data(r,"top","raw_viewport").update(id=17),
            lambda r:data(r,"inner","inside_top").update(same_frame=False),
            lambda r:data(r,"inner","frame_before").update(matched=False),
            lambda r:data(r,"inner","move").update(scroll=[50,35,44]),
            lambda r:data(r,"inner","move").update(dpr=1.2),
            lambda r:data(r,"inner","move").update(closed=[True,1]),
            lambda r:data(r,"inner","visible").update(hresult=0),
            lambda r:data(r,"inner","visible").update(extra="unknown"),
            lambda r:r[0].update(runtime="unknown"),
            lambda r:r[-1].update(productReady=True),
            lambda r:r[-1].update(frameAtomicityProven=True),
            lambda r:r.pop(4),
            lambda r:r.insert(4,copy.deepcopy(r[4])),
            lambda r:r.__setitem__(slice(4,6),r[4:6][::-1]),
        ]
        for idx,mutation in enumerate(mutations):
            with self.subTest(idx=idx),self.assertRaises(ValueError):
                r=fixture();mutation(r);m.verify(r)
    def test_duplicate_wire_keys_and_extra_output(self):
        r=fixture();wire="\n".join("GEOMETRY "+json.dumps(x) for x in r)
        self.assertEqual(m.load_records(wire),r)
        for bad in ['GEOMETRY {"kind":"step","kind":"complete"}','GEOMETRY {"n":NaN}',wire+"\nother"]:
            with self.assertRaises(ValueError):m.load_records(bad)

if __name__=="__main__": unittest.main(verbosity=2)
