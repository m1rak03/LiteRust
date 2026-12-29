//! Nonshipping two-phase host transaction. C96 Document/OpenLink/MenuClock.
//! Only after a separately verified native selection. No website IPC, no COM.
use crate::navigation_context::{Document,OpenedLink,Scope,TabKey,opened_link,related_tabs,LinkCause};
use crate::link_lineage::MenuClock;
use crate::storage::{BrowserData,Tab,MAX_TABS};
use std::collections::{HashMap,HashSet};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Gate {pub owner:u64,pub activation:u64,pub document:Document}
pub struct Selection {pub gate:Gate,pub serial:u64,pub target:String}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct Ticket {pub owner:u64,pub serial:u64,pub child:TabKey,pub generation:u64}
pub trait HiddenController {fn key(&self)->Ticket;}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub struct NativeFailed;
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub struct AutoGroup(pub Document);
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Snapshot {pub child:u64,pub active:u64,pub group:Option<AutoGroup>,pub native_live:bool,pub in_strip:bool}
struct Reservation<H>{ticket:Ticket,gate:Gate,target:String,background:bool,handle:Option<H>}
struct Derived {source:Document,edge:OpenedLink}
pub struct Stage<H:HiddenController>{
 pub owner:u64,pub data:BrowserData,pub private:bool,pub scope:Scope,pub menu:MenuClock,
 pub next_tab:u64,pub next_generation:u64,pub next_serial:u64,pub live:HashMap<u64,H>,
 pub fresh_history:HashSet<u64>,pub publications:Vec<Snapshot>,pub history_start:Vec<u64>,pub dirty_requests:usize,
 pending:HashMap<u64,Reservation<H>>,derived:HashMap<TabKey,Derived>,
}
impl<H:HiddenController> Stage<H>{
 pub fn new(owner:u64,scope:Scope,data:BrowserData)->Self {
  Self{owner,scope,data,private:false,menu:MenuClock::default(),next_tab:2,next_generation:2,next_serial:1,
    live:HashMap::new(),fresh_history:HashSet::new(),publications:vec![],history_start:vec![],dirty_requests:0,
    pending:HashMap::new(),derived:HashMap::new()}
 }
 fn strip_valid(&self)->bool{
  let mut seen=HashSet::with_capacity(MAX_TABS);
  self.data.tabs.len()<=MAX_TABS && self.data.tabs.iter().all(|t|t.id!=0&&seen.insert(t.id))
 }
 fn allowed(&self,g:Gate)->bool{
  self.owner!=0 && g.owner==self.owner && g.activation!=0 && !self.private
    && self.data.browser_settings.history_enabled && g.document.tab.scope==self.scope
    && g.document.view!=0 && g.document.navigation!=0 && self.strip_valid()
    && self.data.tabs.get(self.data.active).is_some_and(|t|t.id==g.document.tab.tab)
 }
 fn child_absent(&self,t:Ticket)->bool{
  t.child.scope==self.scope && t.child.tab!=0 && !self.data.tabs.iter().any(|tab|tab.id==t.child.tab)
   && !self.live.contains_key(&t.child.tab) && !self.fresh_history.contains(&t.child.tab)
   && !self.derived.contains_key(&t.child)
 }
 fn matches(&self,t:Ticket)->bool {
  t.owner==self.owner && self.pending.get(&t.serial).is_some_and(|r|r.ticket==t)
 }
 pub fn reserve(&mut self,s:Selection,current:Option<Gate>)->Option<Ticket>{
  let gate=s.gate;
  if current!=Some(gate)||!self.allowed(gate){return None;}
  // No URL is used as identity. Only the owner-provided prevalidated target.
  let authority=s.target.split_once("://")?.1.split(['/', '?', '#']).next()?;
  if authority.contains('@')||s.target.contains('\\')||!crate::storage::valid_web_url(&s.target)
    ||!crate::security::safe_top_level_navigation(&s.target){return None;}
  if !self.menu.consume(s.serial){return None;}
  if self.data.tabs.len().checked_add(self.pending.len())?>=MAX_TABS{return None;}
  let next_tab=self.next_tab.checked_add(1)?;
  let next_generation=self.next_generation.checked_add(1)?;
  let next_serial=self.next_serial.checked_add(1)?;
  let t=Ticket{owner:self.owner,serial:self.next_serial,child:TabKey{scope:self.scope,tab:self.next_tab},generation:self.next_generation};
  if t.generation==0||t.serial==0||!self.child_absent(t)||
    self.pending.values().any(|r|r.ticket.child==t.child||r.ticket.generation==t.generation)||
    self.pending.contains_key(&t.serial)||self.live.values().any(|h|h.key().generation==t.generation)
    || opened_link(LinkCause::TopLevelUserLink,Some(gate.document),Some(gate.document),t.child).is_none(){return None;}
  // Reserve high-water IDs once: failures leave a gap, never recycle a
  // key that a late controller callback might still reference.
  self.next_tab=next_tab;self.next_generation=next_generation;self.next_serial=next_serial;
  let previous=self.pending.insert(t.serial,Reservation{ticket:t,gate,target:s.target,background:self.data.browser_settings.background_links,handle:None});
  debug_assert!(previous.is_none());Some(t)
 }
 pub fn ack(&mut self,t:Ticket,r:Result<H,NativeFailed>)->bool{
  // Never let a late foreign receipt clear another reservation. Its resource
  // remains owned by r and is dropped on rejection.
  if !self.matches(t){return false;}
  if t.child.scope!=self.scope||self.private||!self.data.browser_settings.history_enabled{
    self.pending.remove(&t.serial);return false;
  }
  if self.pending.get(&t.serial).is_some_and(|p|p.handle.is_some()){return false;}
  match r{
   Ok(handle) if handle.key()==t=>{
     self.pending.get_mut(&t.serial).expect("matched").handle=Some(handle);true
   }
   _=>{self.pending.remove(&t.serial);false}
  }
 }
 pub fn commit(&mut self,t:Ticket,current:Option<Gate>)->Option<u64>{
  if !self.matches(t){return None;}
  let gate=self.pending.get(&t.serial)?.gate;
  if current!=Some(gate)||!self.allowed(gate)||!self.child_absent(t)||self.data.tabs.len()>=MAX_TABS{
    self.pending.remove(&t.serial);return None;
  }
  // A valid pre-ack call does not consume the future readiness result.
  self.pending.get(&t.serial)?.handle.as_ref()?;
  let r=self.pending.remove(&t.serial)?;
  let handle=r.handle?;
  if handle.key()!=t{return None;}
  let edge=opened_link(LinkCause::TopLevelUserLink,Some(r.gate.document),current.map(|g|g.document),t.child)?;
  let mut tab=Tab::web(&r.target);
  if tab.group.is_some(){return None;}
  let dirty=self.dirty_requests.checked_add(1)?;
  tab.id=t.child.tab;
  // Prepare everything before exposing the model. There are no native
  // calls, callbacks, user commands or history loads in this commit block.
  // Real UI/disk publication requires a later independent adapter gate.
  let id=tab.id;
  self.data.tabs.push(tab);
  if !r.background{self.data.active=self.data.tabs.len()-1;}
  self.live.insert(id,handle);
  self.derived.insert(t.child,Derived{source:r.gate.document,edge});
  self.fresh_history.insert(id);
  let active=self.data.tabs[self.data.active].id;
  // This is the first fixture publication: both actual inserted child and
  // independently typed auto-group ownership are already present.
  let observed_group=self.group(id);
  self.publications.push(Snapshot{child:id,active,group:observed_group,
    native_live:self.live.contains_key(&id),in_strip:self.data.tabs.iter().any(|tab|tab.id==id)});
  self.history_start.push(id);
  self.dirty_requests=dirty;
  Some(id)
 }
 pub fn cancel(&mut self,t:Ticket)->bool{if !self.matches(t){false}else{self.pending.remove(&t.serial);true}}
 pub fn boundary(&mut self,scope:Scope){
   self.scope=scope;self.pending.clear();self.derived.clear();let _=self.menu.begin();
 }
 pub fn manual_override(&mut self,id:u64){self.derived.remove(&TabKey{scope:self.scope,tab:id});}
 pub fn group(&self,id:u64)->Option<AutoGroup>{
   if self.private||!self.data.browser_settings.history_enabled||!self.strip_valid(){return None;}
   let tab=self.data.tabs.iter().find(|s|s.id==id)?;
   if tab.group.is_some(){return None;}
   self.derived.get(&TabKey{scope:self.scope,tab:id}).filter(|d|d.source.tab.scope==self.scope).map(|d|AutoGroup(d.source))
 }
 pub fn members(&self,id:u64)->Vec<u64>{
   if self.group(id).is_none(){return vec![];}
   let strip=self.data.tabs.iter().map(|tab|{
    let key=TabKey{scope:self.scope,tab:tab.id};
    let edge=if self.group(tab.id).is_some(){self.derived.get(&key).map(|d|d.edge)}else{None};
    (key,edge)
   }).collect::<Vec<_>>();
   related_tabs(TabKey{scope:self.scope,tab:id},&strip)
 }
 pub fn pending_count(&self)->usize{self.pending.len()}
}
