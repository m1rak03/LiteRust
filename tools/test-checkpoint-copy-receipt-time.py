"""Local #5 receipt deadline regression, not Windows or focus evidence.
No network, private profile, sleeps, repository writes, or release-gate changes.
Run: python3 tools/test-checkpoint-copy-receipt-time.py [checkout]
"""

import argparse,json,pathlib,shutil,subprocess,tempfile
p=argparse.ArgumentParser()
p.add_argument('repo',type=pathlib.Path,nargs='?',default=pathlib.Path(__file__).resolve().parents[1])
p.add_argument('--target-dir',type=pathlib.Path)
args=p.parse_args()
root=args.repo.resolve(strict=True)
stub=r'''use std::{cell::{Cell, RefCell},collections::HashMap};
use literust_browser::checkpoint_context_transfer as copy;
#[path = "@STAGES@"] mod stages;
use stages::{Probe,Stage};
static OWNED_FIXTURE: Probe = Probe::new();
thread_local! {
    static CLOCK:Cell<u64> = const { Cell::new(0) };
    static NATIVE_READ_COMPLETES:Cell<u64> = const { Cell::new(0) };
}
fn tick() -> u64 { CLOCK.with(Cell::get) }
fn enabled() -> bool { true }
#[derive(Clone)]
struct Seed {plan:Plan, window:u64, tab:u64, first:Option<(u64,u64)>, focus_seen:bool, deadline_ms:u64}
#[derive(Default)]
struct State {incoming:Option<Seed>, host:Host,slot:ContextSlot,has_copy:bool}
impl State {
   fn native_focus_revoked(&self)->bool{false}
   fn native_receipt_ready(&self)->bool{true}
   fn discard_card(&mut self){self.slot.discard();self.has_copy=false;}
}
struct Work {copy:RefCell<State>}
struct Data {task_checkpoints:TaskCheckpoints}
struct P {generation:u64}
struct Browser {
   navigation_work:Work,print_window_instance:u64,usage_clock:u64,
   private_mode:bool,close_requested:bool,restart_requested:bool,
   pages:HashMap<u64,P>,data:Data
}
impl Browser {
   fn new(win:u64, state:State,store:TaskCheckpoints)->Self {
      Self{navigation_work:Work{copy:RefCell::new(state)}, print_window_instance:win,usage_clock:1,
      private_mode:false,close_requested:false,restart_requested:false,pages:[(9,P{generation:10})].into(),data:Data{task_checkpoints:store}}
   }
   fn work_available(&self)->bool{true}
   fn sync_toolbar(&self){}
   fn sync_work_center(&self){}
   fn workspace_id(&self)->u32{0}
   fn active_id(&self)->u64{9}
   fn current_url(&self)->&str{URL}
   fn smart_close_foreground(&self)->bool{CLOCK.with(|n|n.set(NATIVE_READ_COMPLETES.with(Cell::get)));true}
   fn checkpoint_return_occupied(&self)->bool{false}
}
struct Src(copy::Source<'static>);
impl Src {fn source(&self)->copy::Source<'static>{self.0}}
fn source_snapshot(b:&Browser,_:bool)->Option<Src>{Some(Src(context(&b.data.task_checkpoints).source))}
fn still_source(_:&Browser,_:&Src)->bool{true}
#[derive(PartialEq,Eq)]
struct D{controller:u64,epoch:u64,tab:u64}
impl D {fn owner(&self)->copy::Owner<'static>{dest()}}
fn live_owner(_:&Browser,_:bool)->Option<D>{Some(D{controller:10,epoch:1,tab:9})}
fn cached_owner(b:&Browser,f:bool)->Option<D>{live_owner(b,f)}
mod bridge {
use super::*;
use literust_browser::checkpoint_copy_protocol as protocol;
// Function reject and process inserted verbatim below.
'''
checks=r'''}
fn run_crossing(entry:u64, native_returns:u64, seed_deadline:u64)->(bool,bool,bool){
    // Real pure protocol: approval at t=3 expires (exclusively) at 30003.
    let s=fixture(); let c=context(&s); let mut h=Host::default(); let p=ready(&mut h,&s,c);
    assert_eq!(h.deadline_ms(),Some(30003));
    let seed=Seed{plan:p,window:8,tab:9,first:Some((10,1)),focus_seen:true,deadline_ms:seed_deadline};
    let windows=[Browser::new(2,State{host:h,..Default::default()},s),
                 Browser::new(8,State{incoming:Some(seed),..Default::default()},fixture())];
    CLOCK.with(|t|t.set(entry)); NATIVE_READ_COMPLETES.with(|t|t.set(native_returns));
    bridge::process(&windows);
    let mut to=windows[1].navigation_work.copy.borrow_mut();
    let is_visible=to.slot.view(Some(dest())).is_some();
    let approval=windows[0].navigation_work.copy.borrow().host.deadline_ms().is_some();
    assert!(to.incoming.is_none());
    (is_visible,to.has_copy,approval)
}
#[test] fn real_process_receipt_before_both_deadlines_installs(){assert_eq!(run_crossing(30000,30002,31000),(true,true,false));}
#[test] fn real_process_source_approval_expires_during_native_read(){assert_eq!(run_crossing(30001,30003,31000),(false,false,false));}
#[test] fn real_process_seed_expires_during_native_read(){assert_eq!(run_crossing(29990,29999,29999),(false,false,false));}
'''
src=(root/'src/checkpoint_copy_host.rs').read_text(encoding='utf-8')
# The receipt harness supplies synthetic Windows facts (including enabled()).
# Keep verbatim production reject/process, not the real-platform activation test.
body_start=src.index('fn reject(windows:')
body_end=src.index('\n#[cfg(test)]\nmod activation_tests {',body_start)
body=src[body_start:body_end]
mock=stub.replace('"@STAGES@"',json.dumps(str(root/'src/checkpoint_copy_stages.rs'),ensure_ascii=False))
harness=(root/'tests/checkpoint_copy_protocol.rs').read_text(encoding='utf-8')+'\n'+mock+body+checks
with tempfile.TemporaryDirectory(prefix='literust-receipt-qa-') as tmp:
    tmp=pathlib.Path(tmp)
    (tmp/'tests').mkdir()
    (tmp/'tests'/'receipt.rs').write_text(harness,encoding='utf-8')
    shutil.copy2(root/'Cargo.lock',tmp/'Cargo.lock')
    (tmp/'Cargo.toml').write_text('[package]\nname="receipt-qa"\nversion="0.0.0"\nedition="2021"\n[dependencies]\nserde_json="1"\nliterust-browser={path='+json.dumps(str(root),ensure_ascii=False)+',default-features=false}\n',encoding='utf-8')
    cmd=['cargo','test','--offline','--manifest-path',str(tmp/'Cargo.toml'),'--test','receipt']
    if args.target_dir: cmd+=['--target-dir',str(args.target_dir.resolve())]
    subprocess.run(cmd+['--','--test-threads=1'],check=True)
