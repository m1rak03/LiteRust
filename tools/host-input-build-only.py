"""Build-only admission and packaging of the previously reviewed #24 fixture.

No Runtime acquisition, installation, execution, native gestures or release.
The exact C98 baseline and approved example bytes are pinned independently.
"""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile

BASE_TREE = "69000fcf72ac38048388bac314a1de1fecf8ad0c"
BASE_COMMIT = "1858ca788a292a38a5980283d0004e69b0703d30"
BRANCH = "diagnostic/host-input-build-c98"
WORKFLOW = ".github/workflows/host-input-build-only.yml"
GUARDS = (".github/workflows/windows-build.yml", ".github/workflows/upgrade-shutdown.yml")
GUARD_ADDITIONS = {
    GUARDS[0]: (b"  push:\n  pull_request:\n", b"  push:\n    branches-ignore: ['diagnostic/host-input-build-c98']\n  pull_request:\n"),
    GUARDS[1]: (b"  push:\n    paths:\n", b"  push:\n    branches-ignore: ['diagnostic/host-input-build-c98']\n    paths:\n"),
}
FIXTURE = {
    "examples/heading_wheel_host_input.rs": "f5c0de41665914998ff02f1da791163e5e9eb83e9d3ece70e84a8eeae3f3b1c0",
    "examples/host_input/dpi_gate.rs": "7aade0204f9b4adb9a7c6771666318bf733ec54c2d5531e8499d8d9d5660f065",
    "examples/host_input/fixed.rs": "09aade34868a0dd953d289a8984caa4b2787fddc8be005e1e2ff8a29fbac4b3e",
    "examples/host_input/gate.rs": "bf77f4b9e53f14e4b9a2a24e8b9ee143bb754ccb005c4dd42ae51581d1295de2",
    "examples/host_input/native.rs": "d49304622ae4ed7f4fff0253e9112cc8a3b8456de2abd814c23977050cb3511f",
    "examples/host_input/run-owned-fixture.ps1": "39c634c26acc8425bdf82a81dcdf5c336d99608b09e363f190c8972b19bb771a",
    "examples/host_input/verify-prepared-runtime.ps1": "df9945d830b65500e224952f85e71a44ad8da633768686ab821c12b26b125c3e",
}
ADDITIONS = tuple(FIXTURE) + (WORKFLOW, "tools/host-input-build-only.py", "tools/test-host-input-build-only.py")
LOCK_SHA = "d908b05f69bb5e35769de2edffe0ef3190eea05ff03adcefb7a4ad7c65da5278"
CRATE_SHA = "b3a07132775117d6065853d9d1178157b8c90e228de47129d6bce2c7edebedfb"
LOADER_SHA = "86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5"
LOADER_SIZE = 160880
LOADER_MEMBER = "webview2-com-sys-0.39.1/x64/WebView2Loader.dll"

def require(ok, why):
    if not ok:
        raise RuntimeError(why)

def admit_context(env, platform_name):
    exact = {
        "GITHUB_ACTIONS": "true", "RUNNER_ENVIRONMENT": "github-hosted",
        "RUNNER_OS": "Windows", "RUNNER_ARCH": "X64", "GITHUB_EVENT_NAME": "push",
        "GITHUB_REF": f"refs/heads/{BRANCH}", "GITHUB_REPOSITORY": "m1rak03/LiteRust",
        "LITERUST_BUILD_MODE": "build-only",
    }
    return platform_name == "win32" and all(env.get(k) == v for k,v in exact.items()) and not any(k.upper().startswith(("WEBVIEW2_","COREWEBVIEW2_")) for k in env)

def admit_diff(changes):
    return changes == {( "A",p) for p in ADDITIONS} | {("M",p) for p in GUARDS}

def amd64_pe(data):
    if len(data) < 64 or data[:2] != b"MZ":
        return False
    off = int.from_bytes(data[60:64],"little")
    return 64 <= off <= len(data)-6 and data[off:off+4] == b"PE\0\0" and data[off+4:off+6] == b"d\x86"

def sha(data):
    return hashlib.sha256(data).hexdigest()

def file_sha(path):
    d=hashlib.sha256()
    with path.open("rb") as f:
        while b:=f.read(65536):
            d.update(b)
    return d.hexdigest()

def git(root, *args):
    return subprocess.check_output(["git",*args],cwd=root,stderr=subprocess.DEVNULL)

def hex_commit(value):
    return re.fullmatch(r"[0-9a-f]{40}",value) is not None

def exact_source(root, expected_head, *, verify_real_commit=True):
    """Local review may use a synthetic C98 commit with identical baseline tree.

    The execution CLI never disables verification of the actual base commit.
    """
    require(hex_commit(expected_head), "No exact admitted head")
    require(git(root,"rev-parse","--verify","HEAD").decode().strip()==expected_head,"Wrong checked-out head")
    require(git(root,"cat-file","-t",BASE_TREE).decode().strip()=="tree","Exact baseline tree unavailable")
    if verify_real_commit:
        require(git(root,"rev-parse",BASE_COMMIT+"^{tree}").decode().strip()==BASE_TREE,"Wrong known base commit")
        git(root,"merge-base","--is-ancestor",BASE_COMMIT,expected_head)
    require(not git(root,"status","--porcelain=v1","--untracked-files=all"),"Dirty checkout")
    raw=git(root,"diff","--no-renames","--name-status","-z",BASE_TREE,"HEAD").split(b"\0")
    require(raw[-1]==b"" and (len(raw)-1)%2==0,"Invalid Git changed-path output")
    pairs=[(raw[i].decode(),raw[i+1].decode()) for i in range(0,len(raw)-1,2)]
    require(len(pairs)==len(set(pairs)) and admit_diff(set(pairs)),"Diagnostic diff contains other or missing changes")
    # Exact content of the branch-local guard, not generic 'CI disabled'.
    for path,(before,after) in GUARD_ADDITIONS.items():
        old=git(root,"cat-file","blob",BASE_TREE+":"+path)
        require(old.count(before)==1,"Unexpected original trigger shape")
        want=old.replace(before,after,1)
        require(git(root,"cat-file","blob","HEAD:"+path)==want and (root/path).read_bytes()==want,"Guard changes beyond exact branch exclusion")
    for path,digest in FIXTURE.items():
        require(sha(git(root,"cat-file","blob","HEAD:"+path))==digest and file_sha(root/path)==digest,"Unreviewed fixture bytes")
    require(file_sha(root/"Cargo.lock")==LOCK_SHA,"Unexpected locked dependencies")
    return git(root,"rev-parse","HEAD^{tree}").decode().strip()

def pinned_loader(cargo_home):
    archives=list((cargo_home/"registry"/"cache").glob("*/webview2-com-sys-0.39.1.crate"))
    require(len(archives)==1,"Exactly one pinned loader crate required")
    require(file_sha(archives[0])==CRATE_SHA,"Locked loader archive digest mismatch")
    with tarfile.open(archives[0],"r:gz") as t:
        members=[m for m in t.getmembers() if m.name==LOADER_MEMBER]
        require(len(members)==1 and members[0].isfile() and members[0].size==LOADER_SIZE,"Unexpected pinned loader member")
        data=t.extractfile(members[0]).read()
    require(len(data)==LOADER_SIZE and sha(data)==LOADER_SHA and amd64_pe(data),"Pinned AMD64 loader check failed")
    return data

def bounded_name(env, key):
    v=env.get(key,"")
    require(re.fullmatch(r"[0-9]{1,24}",v) is not None,"Invalid diagnostic job identity")
    return v

def target_and_kit(env):
    temp=Path(env["RUNNER_TEMP"]).resolve(strict=True)
    number=bounded_name(env,"GITHUB_RUN_ID")+"-"+bounded_name(env,"GITHUB_RUN_ATTEMPT")
    target=temp/("literust-host-input-target-"+number)
    kit=temp/("literust-host-input-kit-"+number)
    require(Path(env["CARGO_TARGET_DIR"]).resolve()==target,"Wrong build-only target root")
    return target,kit

def package(root,env,expected_head,tree):
    target,kit=target_and_kit(env)
    exe=target/"x86_64-pc-windows-msvc"/"release"/"examples"/"heading_wheel_host_input.exe"
    require(exe.is_file() and exe.resolve()==exe,"Exact standalone executable not found")
    with exe.open("rb") as f:
        require(amd64_pe(f.read(1024*1024)),"Compiled example is not AMD64 PE")
    cargo_home=Path(env.get("CARGO_HOME",str(Path.home()/".cargo")))
    loader=pinned_loader(cargo_home)
    require(not kit.exists(),"Kit already exists; never overwrite")
    kit.mkdir()
    manifest = {}
    paths = {
        "heading_wheel_host_input.exe": exe,
        "run-owned-fixture.ps1": root/"examples/host_input/run-owned-fixture.ps1",
        "verify-prepared-runtime.ps1": root/"examples/host_input/verify-prepared-runtime.ps1",
    }
    for name,src in paths.items():
        b=src.read_bytes()
        (kit/name).write_bytes(b)
        require(sha(b)==file_sha(kit/name),"Packaged copy mismatch")
        manifest[name]=sha(b)
    (kit/"WebView2Loader.dll").write_bytes(loader);manifest["WebView2Loader.dll"]=LOADER_SHA
    evidence = {
        "kind":"standalone_build_only_NOT_RUNTIME_EVIDENCE",
        "base_commit":BASE_COMMIT,"base_tree":BASE_TREE,"source_commit":expected_head,"source_tree":tree,
        "runner_os_version":platform.version(),"runner_image":env.get("ImageVersion") or "unreported",
        "run_id":env["GITHUB_RUN_ID"],"run_attempt":env["GITHUB_RUN_ATTEMPT"],
        "toolchain":"1.101.0/x86_64-pc-windows-msvc","loader_crate_sha256":CRATE_SHA,
        "runtime_package_present":False,"runtime_acquired_or_installed":False,
        "native_wheel_executed":False,"physical_hid_proven":False,"native_default_causality_proven":False,
        "product_feature_ready":False,
    }
    (kit/"SOURCE.json").write_text(json.dumps(evidence,sort_keys=True,indent=2)+"\n",encoding="utf-8",newline="\n")
    manifest["SOURCE.json"]=file_sha(kit/"SOURCE.json")
    (kit/"SHA256SUMS").write_text("".join(f"{digest}  {name}\n" for name,digest in sorted(manifest.items())),encoding="ascii",newline="\n")
    for name,digest in manifest.items():
        require(file_sha(kit/name)==digest,"Kit changed")
    print(json.dumps(evidence,sort_keys=True))
    print("BUILD-ONLY SHA256SUMS:",file_sha(kit/"SHA256SUMS"))

def main():
    require(admit_context(os.environ,sys.platform),"Not the dedicated hosted Windows x64 build-only push")
    require(sys.argv[1:] in (["preflight"],["package"]),"Select exact build-only phase")
    root=Path.cwd().resolve()
    head=os.environ["GITHUB_SHA"]
    tree=exact_source(root,head)
    target_and_kit(os.environ)
    if sys.argv[1]=="preflight":
        print(f"ADMITTED build-only source {head}, tree {tree}; no runtime or input execution")
    else:
        package(root,os.environ,head,tree)

if __name__=="__main__":
    main()
