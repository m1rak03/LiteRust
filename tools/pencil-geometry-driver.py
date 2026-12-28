"""Verify bounded evidence from the owned hosted WebView2 geometry probe.
A successful run is a capability observation, not product admission.
"""
import json
import math
import os
from pathlib import Path
import re
import subprocess

PHASES = [
    ("initial", [0,0,0], 275, [("target", True)], 275, 40, 1.0),
    ("top", [50,0,0], 225, [("raw_viewport", False), ("adjusted", True)], 225, 40, 1.0),
    ("outer", [50,35,0], 190, [("target", True)], 190, 40, 1.0),
    ("inner", [50,35,45], 145, [("outside_top",False),("inside_top",True),("inside_bottom",True),("outside_bottom",False)], 155,30,.75),
    ("hidden",[50,35,80],110,[("hidden_top",False),("hidden_mid",False),("hidden_bottom",False)],0,0,0.0),
    ("reset",[0,0,0],275,[("target",True)],275,40,1.0),
    ("covered",[0,0,0],275,[("target",True)],275,40,1.0),
]

def require(ok, msg):
    if not ok:
        raise ValueError(msg)

def keys(value, expected):
    require(isinstance(value,dict) and set(value)==set(expected),"unexpected evidence schema")

def exact(actual, expected):
    require(type(actual) is type(expected) and actual==expected, "unexpected evidence value")

def number(x):
    require(type(x) in (int,float) and math.isfinite(x),"nonfinite or nonnumeric evidence")
    return x

def near(actual, expected, tolerance=1e-6):
    require(abs(number(actual)-expected)<=tolerance,"geometry differs from independent fixture")

def quad(y,height=40):
    return [180,y,280,y,280,y+height,180,y+height]

def verify_quad(actual,expected):
    require(isinstance(actual,list) and len(actual)==8,"invalid quad length")
    for x,y in zip(actual,expected): near(x,y)

def list_of_quads(value,expected):
    require(isinstance(value,list) and len(value)==len(expected),"unexpected quad count")
    for a,b in zip(value,expected): verify_quad(a,b)

def no_duplicates(pairs):
    obj={}
    for k,v in pairs:
        require(k not in obj,"duplicate JSON key")
        obj[k]=v
    return obj

def bad_constant(_):
    raise ValueError("invalid JSON constant")

def load_records(stdout):
    require(len(stdout)<=160000,"evidence too large")
    rows=[]
    for ln in stdout.splitlines():
        require(ln.startswith("GEOMETRY ") and len(ln)<=16000,"unexpected output")
        rows.append(json.loads(ln[9:],object_pairs_hook=no_duplicates,parse_constant=bad_constant))
    return rows

def verify(rows):
    require(isinstance(rows,list) and 50<=len(rows)<=80,"missing or excessive evidence")
    n=rows[0]
    keys(n, ["kind","schema","runtime","dpi","zoom","physical","owned"])
    exact(n["kind"],"native"); exact(n["schema"],1); exact(n["owned"],True)
    require(isinstance(n["runtime"],str) and re.fullmatch(r"[0-9]+(?:\.[0-9]+){3}(?: [A-Za-z0-9 ._-]{1,40})?",n["runtime"]), "missing native WebView2 version")
    require(type(n["dpi"]) is int and 72<=n["dpi"]<=768,"DPI missing")
    near(n["zoom"],1)
    phys=n["physical"]
    require(isinstance(phys,list) and len(phys)==2 and all(type(v) is int and 340<=v<=4000 for v in phys),"invalid controller bounds")
    i=1
    def next_step(phase,label):
        nonlocal i
        require(i<len(rows)-1,"truncated steps")
        r=rows[i]; i+=1
        keys(r,["kind","phase","label","data"]); exact(r["kind"],"step"); exact(r["phase"],phase); exact(r["label"],label)
        return r["data"]
    def flag(phase,label,name):
        d=next_step(phase,label); keys(d,[name]); exact(d[name],True)
    flag("startup","frame","matched")
    flag("startup","enable","enabled")
    target=None; viewport=None; dpr=None; unproven=[]
    def optional(phase, label, expected, ratio=None):
        d=next_step(phase,label)
        require(isinstance(d,dict),"invalid optional capability")
        if d.get("state")=="unproven":
            if "cdp_code" in d:
                keys(d,["state","cdp_code"]); exact(d["cdp_code"],-32601)
                unproven.append(f"{phase}:{label}:cdp_method_not_found")
            else:
                keys(d,["state","hresult"])
                require(type(d["hresult"]) is int and -(2**31)<=d["hresult"]<0,"unknown or ambiguous HRESULT")
                unproven.append(f"{phase}:{label}:hresult:{d['hresult']}")
            return
        keys(d,["state","quads"]+(["ratio"] if ratio is not None else []))
        exact(d["state"],"ok")
        list_of_quads(d["quads"],expected)
        if ratio is not None: near(d["ratio"],ratio)
    for phase,scroll,y,points,vy,vh,ratio in PHASES:
        m=next_step(phase,"move"); keys(m,["scroll","closed","viewport","dpr","cover"])
        exact(m["scroll"],scroll); require(all(type(v) is int for v in m["scroll"]),"bad scroll types")
        exact(m["closed"],[True,True]); require(all(v is True for v in m["closed"]),"bad root flags")
        exact(m["cover"],phase=="covered")
        vp=m["viewport"]; require(isinstance(vp,list) and len(vp)==2 and all(type(v) is int for v in vp) and vp[0]>=420 and vp[1]>=340,"viewport insufficient")
        dp=number(m["dpr"]); near(dp,n["dpi"]/96,0.03)
        for px,css in zip(phys,vp): near(px/css,dp,0.03)
        if viewport is None: viewport=vp; dpr=dp
        else: exact(vp,viewport); near(dp,dpr)
        flag(phase,"frame_before","matched")
        for label,same in points:
            h=next_step(phase,label); keys(h,["id","same_frame"]); exact(h["same_frame"],True)
            require(type(h["id"]) is int and 0<h["id"]<2**32,"invalid backend ID")
            if target is None: target=h["id"]
            exact(h["id"]==target,same)
        d=next_step(phase,"box"); keys(d,["border"]); verify_quad(d["border"],quad(y))
        optional(phase,"content",[quad(y)])
        optional(phase,"visible",[quad(vy,vh)] if vh else [],ratio)
        flag(phase,"frame_after","matched")
    require(i==len(rows)-1,"extra or missing steps")
    c=rows[i]; keys(c,["kind","steps","productReady","frameAtomicityProven"])
    exact(c["kind"],"complete"); exact(c["steps"],i-1); exact(c["productReady"],False); exact(c["frameAtomicityProven"],False)
    return {"runtime":n["runtime"],"dpi":n["dpi"],"zoom":n["zoom"],
            "css_viewport":viewport,"dpr":dpr,"validated_steps":i-1,
            "optional_unproven":unproven,"engine_point_and_box_observed":True,
            "productReady":False,"frameAtomicityProven":False}

def main():
    require(os.name=="nt" and os.environ.get("GITHUB_ACTIONS")=="true" and
        os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted" and os.environ.get("RUNNER_OS")=="Windows","hosted Windows only")
    here=Path("target/release/examples")
    result=subprocess.run([str(here.resolve()/"pencil_geometry_probe.exe"),"--hosted-synthetic-window"],
            cwd=here, capture_output=True,text=True,encoding="utf-8",errors="strict",timeout=85)
    require(len(result.stdout)<=160000 and len(result.stderr)<=32000,"unexpected output size")
    Path(here/"pencil-geometry-probe.log").write_text(result.stdout+"\nSTDERR:\n"+result.stderr,encoding="utf-8")
    require(result.returncode==0,"native probe exited unsuccessfully")
    summary=verify(load_records(result.stdout))
    print(json.dumps(summary,ensure_ascii=True))
    Path(here/"pencil-geometry-probe-summary.json").write_text(json.dumps(summary,indent=2),encoding="utf-8")

if __name__=="__main__":
    main()
