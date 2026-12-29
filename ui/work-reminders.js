'use strict';
// Trusted toolbar only. A passive count, never a page title, URL, sound, popup or OS notification.
// Local time, foreground ownership and the one next wake are decided by the native host.
(() => {
  const byId=id=>document.getElementById(id);
  const badge=byId('work-due-badge'),tools=byId('work-due-tools'),dismiss=byId('work-due-dismiss'),quiet=byId('work-due-quiet');
  const ru=document.documentElement.lang==='ru';
  let live=null;
  function update(s){
    live=state.private_mode===false&&s?.available===true&&Number.isSafeInteger(s.ticket)&&s.ticket>0&&
      typeof s.quiet==='boolean'&&Number.isInteger(s.count)&&s.count>=0&&s.count<=128?s:null;
    const count=live&&!live.quiet?live.count:0;
    const label=count?(ru?'Отложенные страницы, срок наступил: ':'Deferred pages due: ')+count:'';
    const afterDismiss=document.activeElement===dismiss&&!count&&!!live;
    badge.hidden=dismiss.hidden=!count;tools.hidden=!live;
    if(badge.textContent!==(count?String(count):''))badge.textContent=count?String(count):'';
    badge.title=label;badge.setAttribute('aria-label',label);
    dismiss.textContent=count?(ru?'Скрыть эти напоминания до перезапуска':'Dismiss these reminders until restart'):'';
    quiet.textContent=live?(ru?'Тихий режим до перезапуска':'Quiet reminders until restart'):'';
    quiet.setAttribute('aria-pressed',String(live?.quiet===true));
    if(afterDismiss)quiet.focus({preventScroll:true});
  }
  badge.onclick=()=>{
    if(badge.hidden||!live||state.private_mode)return;
    window.openPanel('work-center');
    dismiss.focus();
  };
  dismiss.onclick=()=>{if(live&&!dismiss.hidden&&!state.private_mode)send('work_reminders_dismiss',{ticket:live.ticket});};
  quiet.onclick=()=>{if(live&&!state.private_mode)send('work_reminders_quiet',{ticket:live.ticket,quiet:!live.quiet});};
  window.workReminderUpdate=update;
})();
