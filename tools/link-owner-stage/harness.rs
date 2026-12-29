//! Standalone test adapter; C96 navigation_context.rs + link_lineage.rs exact.
//! Storage, hidden controller and publish are synthetic, no Windows/WebView2.
#[path = "../../src/navigation_context.rs"] mod navigation_context;
#[path = "../../src/link_lineage.rs"] mod link_lineage;
mod stage;
mod storage {
 pub const MAX_TABS:usize=24;
 #[derive(Clone,Debug,PartialEq,Eq)]pub struct Tab{pub id:u64,pub group:Option<u32>,pub url:String}
 impl Tab{pub fn web(s:&str)->Self{Self{id:0,group:None,url:s.into()}}}
 #[derive(Clone,Debug,PartialEq,Eq)]pub struct Settings{pub history_enabled:bool,pub background_links:bool}
 #[derive(Clone,Debug,PartialEq,Eq)]pub struct BrowserData{pub tabs:Vec<Tab>,pub active:usize,pub browser_settings:Settings}
 pub fn valid_web_url(s:&str)->bool{matches!(s,"https://fixture.invalid/root"|"https://fixture.invalid/child"|"https://fixture.invalid/manual"|"https://fixture.invalid/source?q=ephemeral"|"https://target.invalid/next")}
}
mod security{pub fn safe_top_level_navigation(s:&str)->bool{crate::storage::valid_web_url(s)}}
#[cfg(test)]mod tests{
 use crate::stage::*;use crate::storage::{Tab,BrowserData,Settings,MAX_TABS};
 use crate::navigation_context::{Scope,TabKey,Document};use std::{rc::Rc,cell::Cell};
 const ROOT:&str="https://fixture.invalid/root";const DEST:&str="https://fixture.invalid/child";
 #[derive(Debug)]struct Native{key:Ticket,drops:Rc<Cell<u32>>}
 impl HiddenController for Native{fn key(&self)->Ticket{self.key}}
 impl Drop for Native{fn drop(&mut self){self.drops.set(self.drops.get()+1)}}
 fn native(t:Ticket,d:&Rc<Cell<u32>>)->Native{Native{key:t,drops:d.clone()}}
 fn scope(owner:u64,w:u32,e:u64)->Scope{Scope::normal(owner,w,e,false,true).unwrap()}
 fn owner(id:u64,bg:bool)->(Stage<Native>,Gate){
  let sc=scope(id,0,1);let mut root=Tab::web(ROOT);root.id=1;
  let data=BrowserData{tabs:vec![root],active:0,browser_settings:Settings{history_enabled:true,background_links:bg}};
  let gate=Gate{owner:id,activation:1,document:Document{tab:TabKey{scope:sc,tab:1},view:1,navigation:1}};
  (Stage::new(id,sc,data),gate)
 }
 fn offer(w:&Stage<Native>,g:Gate,target:&str)->Selection{Selection{gate:g,serial:w.menu.begin().unwrap(),target:target.into()}}
 fn reserve(w:&mut Stage<Native>,g:Gate)->Ticket{let s=offer(w,g,DEST);w.reserve(s,Some(g)).expect("legitimate reservation")}
 fn none(w:&Stage<Native>){assert!(w.publications.is_empty()&&w.history_start.is_empty()&&w.fresh_history.is_empty()&&w.live.is_empty());assert_eq!(w.dirty_requests,0);}
 fn ordinary(w:&mut Stage<Native>,group:Option<u32>)->u64{let id=w.next_tab;w.next_tab+=1;let mut t=Tab::web(DEST);t.id=id;t.group=group;w.data.tabs.push(t);id}
 #[test]fn native_failure_and_cancel_leave_model_history_dirty_untouched(){
  let(mut w,g)=owner(1,true);let before=w.data.clone();let t=reserve(&mut w,g);
  assert_eq!(w.data,before);none(&w);assert_eq!(w.pending_count(),1);
  assert!(!w.ack(t,Err(NativeFailed)));assert_eq!(w.pending_count(),0);none(&w);
  let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));
  assert!(w.cancel(t));assert_eq!(d.get(),1);assert_eq!(w.data,before);none(&w);assert_eq!(w.commit(t,Some(g)),None);
 }
 #[test]fn ack_is_not_commit_and_exact_child_group_exists_before_first_publish(){
  for bg in [true,false]{
   let(mut w,g)=owner(2,bg);let before=w.data.clone();let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));
   assert_eq!(w.commit(t,Some(g)),None);assert_eq!(w.pending_count(),1);none(&w);
   assert!(w.ack(t,Ok(native(t,&d))));assert_eq!(w.data,before);none(&w);
   let id=w.commit(t,Some(g)).unwrap();assert_eq!(id,t.child.tab);assert_eq!(w.data.tabs.last().unwrap().id,id);
   assert_eq!(w.history_start,[id]);assert_eq!(w.dirty_requests,1);assert_eq!(w.group(id),Some(AutoGroup(g.document)));
   let p=&w.publications[0];assert_eq!(p.child,id);assert_eq!(p.group,Some(AutoGroup(g.document)));assert!(p.native_live&&p.in_strip);
   assert_eq!(p.active,if bg{1}else{id});assert!(w.live.contains_key(&id)&&w.fresh_history.contains(&id));
   assert_eq!(d.get(),0);assert_eq!(w.commit(t,Some(g)),None);assert_eq!(w.dirty_requests,1);
  }
 }
 #[test]fn foreign_and_wrong_generation_ack_drop_their_resources(){
  let(mut a,ga)=owner(3,true);let(mut b,gb)=owner(4,true);let ta=reserve(&mut a,ga);let tb=reserve(&mut b,gb);
  let d=Rc::new(Cell::new(0));assert!(!b.ack(ta,Ok(native(ta,&d))));assert_eq!(d.get(),1);assert_eq!(b.pending_count(),1);
  assert_eq!(b.commit(ta,Some(gb)),None);let mut wrong=tb;wrong.generation+=1;
  assert!(!b.ack(tb,Ok(native(wrong,&d))));assert_eq!(d.get(),2);assert_eq!(b.pending_count(),0);none(&b);
  assert!(a.ack(ta,Ok(native(ta,&d))));assert!(a.commit(ta,Some(ga)).is_some());
 }
 #[test]fn stale_owner_activation_navigation_view_private_history_and_scope_drop_ready(){
  for mode in 0..8{
   let(mut w,g)=owner(5,true);let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));
   let mut current=Some(g);
   match mode{0=>current.as_mut().unwrap().activation+=1,1=>current.as_mut().unwrap().document.navigation+=1,
    2=>current.as_mut().unwrap().document.view+=1,3=>current.as_mut().unwrap().owner+=1,4=>w.private=true,
    5=>w.data.browser_settings.history_enabled=false,6=>w.boundary(scope(5,1,2)),_=>current=None}
   assert_eq!(w.commit(t,current),None);assert_eq!(d.get(),1);none(&w);assert_eq!(w.pending_count(),0);assert_eq!(w.data.tabs.len(),1);
  }
 }
 #[test]fn late_ack_after_cancel_or_boundary_cannot_create(){
  let(mut w,g)=owner(6,true);let t=reserve(&mut w,g);assert!(w.cancel(t));let d=Rc::new(Cell::new(0));
  assert!(!w.ack(t,Ok(native(t,&d))));assert_eq!(d.get(),1);let t=reserve(&mut w,g);
  w.boundary(scope(6,0,2));assert!(!w.ack(t,Ok(native(t,&d))));assert_eq!(d.get(),2);none(&w);
 }
 #[test]fn equal_targets_out_of_order_and_interleaved_ordinary_keep_exact_child_ids(){
  let(mut w,g)=owner(7,true);let a=reserve(&mut w,g);let popup=ordinary(&mut w,None);let b=reserve(&mut w,g);
  assert_ne!(a.child,b.child);assert_ne!(popup,a.child.tab);assert_ne!(popup,b.child.tab);
  let d=Rc::new(Cell::new(0));assert!(w.ack(b,Ok(native(b,&d))));let second=w.commit(b,Some(g)).unwrap();
  assert!(w.ack(a,Ok(native(a,&d))));let first=w.commit(a,Some(g)).unwrap();
  assert_eq!(first,a.child.tab);assert_eq!(second,b.child.tab);assert_eq!(w.group(popup),None);
  assert_eq!(w.group(first),w.group(second));assert_eq!(w.members(first),vec![second,first]);assert_eq!(w.publications.len(),2);
 }
 #[test]fn repeated_ack_drops_duplicate_not_accepted_handle(){
  let(mut w,g)=owner(8,true);let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));
  assert!(!w.ack(t,Ok(native(t,&d))));assert_eq!(d.get(),1);
  assert_eq!(w.commit(t,Some(g)),Some(t.child.tab));assert_eq!(d.get(),1);assert_eq!(w.dirty_requests,1);
  assert!(!w.ack(t,Ok(native(t,&d))));assert_eq!(d.get(),2);
 }
 #[test]fn manual_group_slot_untouched_and_user_override_never_reappears(){
  let(mut w,g)=owner(9,true);let manual=ordinary(&mut w,Some(42));let old=w.data.tabs.clone();
  let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));let child=w.commit(t,Some(g)).unwrap();
  assert_eq!(&w.data.tabs[..old.len()],old.as_slice());assert_eq!(w.data.tabs.iter().find(|s|s.id==manual).unwrap().group,Some(42));
  assert_eq!(w.data.tabs.iter().find(|s|s.id==child).unwrap().group,None);assert!(w.group(child).is_some());
  w.data.tabs.iter_mut().find(|s|s.id==child).unwrap().group=Some(42);assert!(w.group(child).is_none());w.manual_override(child);
  w.data.tabs.iter_mut().find(|s|s.id==child).unwrap().group=None;assert!(w.group(child).is_none());
 }
 #[test]fn privacy_boundary_hides_and_clears_provenance_not_live_controller(){
  let(mut w,g)=owner(10,true);let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));
  let child=w.commit(t,Some(g)).unwrap();assert!(w.group(child).is_some());
  w.private=true;assert!(w.group(child).is_none());w.private=false;w.data.browser_settings.history_enabled=false;assert!(w.group(child).is_none());
  w.data.browser_settings.history_enabled=true;w.boundary(scope(10,0,2));assert!(w.group(child).is_none());assert!(w.live.contains_key(&child));assert_eq!(d.get(),0);
 }
 #[test]fn full_strip_collision_duplicate_strip_or_lost_active_drop_ready_no_publish(){
  for mode in 0..4{
   let(mut w,g)=owner(11,true);let t=reserve(&mut w,g);let d=Rc::new(Cell::new(0));assert!(w.ack(t,Ok(native(t,&d))));
   match mode{0=>while w.data.tabs.len()<MAX_TABS{ordinary(&mut w,None);},1=>{let mut dup=Tab::web(DEST);dup.id=t.child.tab;w.data.tabs.push(dup);},
     2=>{ordinary(&mut w,None);w.data.active=1;},_=>w.data.tabs.push(w.data.tabs[0].clone())}
   let before=w.data.clone();assert_eq!(w.commit(t,Some(g)),None);assert_eq!(w.data,before);assert_eq!(w.pending_count(),0);assert_eq!(d.get(),1);none(&w);
  }
 }
 #[test]fn invalid_fixture_target_replay_and_foreign_source_never_reserve(){
  let(mut w,g)=owner(12,true);
  for bad in ["javascript:1","file:///tmp/no","about:blank","https://@fixture.invalid/","https://u:p@fixture.invalid/"]{
   let s=offer(&w,g,bad);assert!(w.reserve(s,Some(g)).is_none());
  }
  let(_,foreign)=owner(90,true);let s=offer(&w,foreign,DEST);assert!(w.reserve(s,Some(g)).is_none());
  let s=offer(&w,g,DEST);let old=Selection{gate:s.gate,serial:s.serial,target:s.target.clone()};let t=w.reserve(s,Some(g)).unwrap();
  assert!(w.reserve(old,Some(g)).is_none());assert_eq!(w.pending_count(),1);assert!(w.cancel(t));none(&w);
 }
 #[test]fn overflow_reservation_counters_fail_without_partial_increment(){
  for i in 0..3{
   let(mut w,g)=owner(13,true);match i{0=>w.next_tab=u64::MAX,1=>w.next_generation=u64::MAX,_=>w.next_serial=u64::MAX}
   let before=(w.next_tab,w.next_generation,w.next_serial);let s=offer(&w,g,DEST);
   assert!(w.reserve(s,Some(g)).is_none());assert_eq!((w.next_tab,w.next_generation,w.next_serial),before);assert_eq!(w.pending_count(),0);none(&w);
  }
 }
 #[test]fn real_c96_lineage_empty_until_distinct_child(){
   let(_,g)=owner(14,true);let mut lineage=crate::link_lineage::Lineage::default();
   assert!(lineage.is_empty());assert!(!lineage.knows(g.document.tab));
   lineage.record(g.document,Some(g.document),None);assert!(lineage.is_empty());
   let child=TabKey{scope:g.document.tab.scope,tab:2};lineage.record(g.document,Some(g.document),Some(child));
   assert!(!lineage.is_empty());assert!(lineage.knows(child));assert!(!lineage.knows(g.document.tab));
 }
}
