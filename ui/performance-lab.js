// Trusted toolbar only. No polling when closed; no website, disk, network or OS input.
((mount) => {
  'use strict';
  const by = id => document.getElementById('lab-' + id);
  const en = document.documentElement.lang === 'en';
  const pick = (ru, english) => en ? english : ru;
  let lab = null;
  // The Settings entry and native hooks are available from startup. The
  // first non-null scope comes from opening the Lab panel, not from clicking
  // its launcher or receiving a late native reply. Keep one mount per toolbar.
  window.performanceLabScope = value => {
    if (!lab && value != null) lab = mount(by, en, pick);
    lab?.setScope(value);
  };
  window.performanceLabReply = p => lab?.reply(p);
  // Register these in their original order relative to other toolbar modules.
  // Hidden, never-opened Lab does no work on a lifecycle event.
  document.addEventListener('visibilitychange',()=>{if(document.hidden)lab?.leave();});
  window.addEventListener('blur',()=>lab?.leave());
  window.addEventListener('pagehide',()=>lab?.leave());
  document.getElementById('open-performance-lab').onclick=()=>send('show_performance_lab');
  by('refresh').textContent=pick('Измерить сейчас','Measure now');
})((by, en, pick) => {
  'use strict';
  const na = '—', count = n => Number.isSafeInteger(n) && n >= 0;
  const num = new Intl.NumberFormat(en ? 'en' : 'ru', { maximumFractionDigits: 1 });
  // A printed lower bound must not round upward. Work from integer bytes
  // before forming tenths, even near the largest safe JS integer.
  const lowerMiB = n => Math.floor(n / 1048576) + Math.floor(n % 1048576 * 10 / 1048576) / 10;
  const lowerTenth = n => {
    const scaled=Math.floor(n*10);
    return scaled/10>n ? (scaled-1)/10 : scaled/10;
  };
  const mem = (n,lower=false) => count(n) ? num.format(lower?lowerMiB(n):n/1048576) + ' MiB' : na;
  const f = (n,s,lower=false) => n == null ? na : num.format(lower?lowerTenth(n):n)+s;
  const names = ['private','working','cpu','process','loaded','unloaded','service','mem-coverage','cpu-coverage'];
  // X-ray is a read-only mirror of already accepted Lab observations. Resolve
  // its visible fields only on lazy mount, never add probes or background work.
  const xray = Object.fromEntries([
    ['private','private'],['working','working'],['cpu','cpu'],
    ['mem-coverage','mem-coverage'],['cpu-coverage','cpu-coverage'],
    ['frame-result','frame'],['loop-result','timer']
  ].map(([source,destination])=>[source,by('xray-'+destination)]));
  const show = (id,text) => {
    by(id).textContent=text;
    if(xray[id])xray[id].textContent=text;
  };
  const clear = () => names.forEach(k => show(k,na));
  let scope = null, next = 0, pending = null, run = null, last = null, baseline = null, initiator = null;
  let wake = 0, deadline = 0, frame = 0, frameTimeout = 0;
  // The timer probe has its own single bounded run; it never sends native IPC.
  let loopTask = null;
  const LOOP_INTERVAL = 50, LOOP_COUNT = 24, LOOP_MAX = 5000;
  function stopLoop(){
    if(loopTask){
      clearTimeout(loopTask.timer);clearTimeout(loopTask.deadline);loopTask=null;
      by('loop-status').textContent=pick('Остановлено.','Stopped.');
    }
    by('loop-start').disabled=false;
    // Keep local Stop enabled until stop() restores still-owned focus.
  }
  const scoped = value => value && !value.private_mode && value.url === 'literust://performance-lab'
    && value.service_panel === 'performance-lab' && value.tabs?.[value.active]
    ? JSON.stringify([value.current_profile ?? '',value.current_workspace ?? 0,value.tabs[value.active].id]) : null;
  const stop = (restoreFocus=false) => {
    const owner=scope;
    const active=document.activeElement;
    const focusedStop=active===by('stop') || (loopTask && active===by('loop-stop')) ? active : null;
    const canRestore=()=>owner && scope===owner && scope===scoped(state) &&
      panelName==='performance-lab' && !document.hidden && document.hasFocus() &&
      !by('content').closest('[hidden],[inert]') && focusedStop && document.activeElement===focusedStop;
    const target=restoreFocus && canRestore()?initiator:null;
    stopLoop();
    clearTimeout(wake); clearTimeout(deadline); cancelAnimationFrame(frame); clearTimeout(frameTimeout);
    frame = 0; pending = null; run = null; initiator=null;
    by('refresh').disabled = by('start').disabled = by('frames').disabled = false;
    // Move only the still-owned keyboard focus, before disabling Stop.
    if(target && canRestore())target.focus({preventScroll:true});
    by('stop').disabled = by('loop-stop').disabled = true;
  };
  const reset = () => {
    stop(); clear(); baseline = last = null; by('history').replaceChildren(); by('comparison').textContent = na;
    by('environment').textContent = na; by('status').textContent = ''; by('baseline').disabled = true;
    show('frame-result',na);show('loop-result',na);by('loop-status').textContent='';
  };
  const setScope = value => { const k = scoped(value); if(k !== scope){ scope = k; reset(); } };
  function request(){
    if(!scope || pending || frame || loopTask || document.hidden || !by('content').isConnected) return;
    const [,workspace,tab] = JSON.parse(scope);
    if(!run || run.done===0)initiator=run?by('start'):by('refresh');
    const request = ++next;
    pending = {request,workspace,tab}; by('refresh').disabled = by('start').disabled = by('frames').disabled = true; by('stop').disabled = false;
    by('loop-start').disabled=true;
    by('status').textContent = pick('Идёт измерение…','Measuring…');
    deadline = setTimeout(() => { stop(by('stop').matches(':focus-visible')); clear(); last=null; by('baseline').disabled=true; by('comparison').textContent=na;
      by('status').textContent=pick('Нет свежего ответа. Повторите замер.','No fresh response. Measure again.'); }, 3500);
    send('performance_lab_sample',pending);
  }
  function compatible(a,b){
    if(!a || !b || !a.complete || !b.complete) return false;
    const e=a.environment, other=b.environment;
    return e.runtime && e.build && e.platform && e.runtime===other.runtime && e.build===other.build && e.platform===other.platform
      && a.sample.process_count===b.sample.process_count && ['total','service','loaded','unloaded'].every(k=>a.tabs[k]===b.tabs[k]);
  }
  function compare(){
    const good = compatible(last,baseline);
    by('comparison').textContent = !baseline ? na : good ? (() => {
      const delta=(last.sample.private_bytes-baseline.sample.private_bytes)/1048576;
      return (delta>0?'+':'')+num.format(delta)+' MiB · '+pick('дельта частной памяти, не оценка ускорения','private commit difference, not a speed score');
    })() : pick('Несопоставимо: среда, вкладки, процессы или покрытие различаются.','Not comparable: environment, tabs, processes or coverage differ.');
  }
  function finish(text,restoreFocus=by('stop').matches(':focus-visible')){stop(restoreFocus);by('status').textContent=text;}
  const reply = p => {
    if(!scope || !pending || !p || !['request','tab','workspace'].every(k=>pending[k]===p[k])) return;
    clearTimeout(deadline);pending=null;
    let s=p.sample;const t=p.tabs,e=p.environment;
    if(!p.ok || !s || !t || !e || typeof s.partial_inventory!=='boolean'
      || !['total','loaded','unloaded','service'].every(k=>count(t[k])) || t.total!==t.loaded+t.unloaded+t.service
      || !(s.process_count===null || count(s.process_count)) || !count(s.memory_coverage)||!count(s.cpu_coverage)
      || (s.process_count!==null && Math.max(s.memory_coverage,s.cpu_coverage)>s.process_count)
      || !['private_bytes','working_set_bytes'].every(k=>s[k]===null||count(s[k]))
      || !(s.cpu_percent===null|| (Number.isFinite(s.cpu_percent)&&s.cpu_percent>=0&&s.cpu_percent<=100))
      || !['build','runtime','platform'].every(k=>e[k]===null || (typeof e[k]==='string' && /^[A-Za-z0-9._+-]{1,64}$/.test(e[k])))){
      clear();last=null;by('environment').textContent=na;by('baseline').disabled=true;compare();
      finish(pick('Нативный замер недоступен. Значений нет.','Native measurement unavailable. No values.'));return;
    }
    if(s.process_count===1 && !s.partial_inventory)s={...s,partial_inventory:true};
    const all=s.process_count, coverage=n=>n+'/'+(all??'?')+(s.partial_inventory?' · '+pick('неполный перечень','partial inventory'):'');
    // Mark partial sums where the number itself is read, not only in a separate row.
    const observed=(value,measured,format)=>{
      if(!measured)return na;
      const lower=s.partial_inventory||all===null||measured!==all,shown=format(value,lower);
      return shown===na?na:(lower?'≥ ':'')+shown;
    };
    show('private',observed(s.private_bytes,s.memory_coverage,mem));
    show('working',observed(s.working_set_bytes,s.memory_coverage,mem));
    show('mem-coverage',coverage(s.memory_coverage));show('cpu-coverage',coverage(s.cpu_coverage));
    show('cpu',observed(s.cpu_percent,s.cpu_coverage,(n,lower)=>f(n,'%',lower)));
    by('process').textContent= all==null ? na : (s.partial_inventory?'≥ ':'')+all;
    for(const k of ['loaded','unloaded','service'])by(k).textContent=t[k];
    by('environment').textContent='LiteRust '+(e.build??na)+' · WebView2 '+(e.runtime??na)+' · '+(e.platform??na);
    const complete=!s.partial_inventory && all>0 && s.memory_coverage===all && s.cpu_coverage===all
      && s.private_bytes!=null && s.working_set_bytes!=null && s.cpu_percent!=null;
    last={environment:e,tabs:t,sample:s,complete};by('baseline').disabled=!complete;compare();
    const row=document.createElement('li');
    row.textContent=new Date().toLocaleTimeString(en?'en':'ru')+' · '+by('private').textContent+' / '+by('working').textContent+' · CPU '+by('cpu').textContent+' · '+pick('процессов: ','processes: ')+by('process').textContent+' · '+(complete?pick('полное покрытие','full coverage'):pick('неполный замер','partial sample'));
    by('history').prepend(row);while(by('history').children.length>12)by('history').lastChild.remove();
    if(run && ++run.done<5){by('status').textContent=pick('Серия: ','Series: ')+run.done+'/5';wake=setTimeout(request,1000);}
    else finish(pick('Измерение завершено.','Measurement complete.'));
  };
  by('refresh').onclick=request;by('start').onclick=()=>{if(!scope || pending || run || frame || loopTask || document.hidden)return;run={done:0};request();};
  by('baseline').onclick=()=>{if(last?.complete){baseline=last;compare();}};
  by('stop').onclick=e=>finish(pick('Остановлено.','Stopped.'),e.detail===0);
  by('frames').onclick=()=>{
    if(!scope || run || pending || frame || loopTask || document.hidden)return;
    initiator=by('frames');
    by('refresh').disabled=by('start').disabled=by('frames').disabled=true;by('stop').disabled=false;show('frame-result',na);
    by('loop-start').disabled=true;
    by('status').textContent=pick('Наблюдение за кадрами этой панели…','Observing frames on this panel…');
    let prev=null;const d=[];
    const tick=t=>{if(!scope||document.hidden){finish(pick('Остановлено.','Stopped.'));return;}
      if(prev!==null)d.push(t-prev);prev=t;
      if(d.length<24){frame=requestAnimationFrame(tick);return;}
      d.sort((a,b)=>a-b);const median=(d[11]+d[12])/2, p95=d[22];
      const result='median '+num.format(median)+' ms · p95 '+num.format(p95)+' ms · n=24';
      by('frame-result').textContent=result;
      // The X-ray's bounded local observation is not a physical paint metric.
      // Invalid callback timing cannot be promoted to an observed signal.
      xray['frame-result'].textContent=d.every(n=>Number.isFinite(n)&&n>=0)
        && d.reduce((a,b)=>a+b,0)<=3000 ? result : na;
      finish(pick('Наблюдение завершено.','Observation complete.'));
    };
    frame=requestAnimationFrame(tick);frameTimeout=setTimeout(()=>finish(pick('Недостаточно видимых кадров.','Not enough visible frames.')),3000);
  };
  const loopVisible = () => Boolean(scope) && scope===scoped(state) &&
    panelName==='performance-lab' && !document.hidden && document.hasFocus() &&
    by('content').isConnected && !by('content').closest('[hidden],[inert]');
  function finishLoop(text,restoreFocus=by('loop-stop').matches(':focus-visible')||by('stop').matches(':focus-visible')){
    stop(restoreFocus);by('loop-status').textContent=text;
  }
  by('loop-start').onclick=event=>{
    if(!loopVisible() || pending || run || frame || loopTask)return;
    const task={owner:scope,start:performance.now(),values:[],timer:0,deadline:0};
    if(!Number.isFinite(task.start))return;
    loopTask=task;initiator=by('loop-start');
    const keyboard=event.detail===0 && document.activeElement===by('loop-start');
    show('loop-result',na);
    by('loop-status').textContent=pick('Замер опоздания таймеров…','Measuring timer lateness…');
    by('refresh').disabled=by('start').disabled=by('frames').disabled=by('loop-start').disabled=true;
    by('stop').disabled=by('loop-stop').disabled=false;
    if(keyboard)by('loop-stop').focus({preventScroll:true});
    const current=()=>loopTask===task && scope===task.owner;
    const unavailable=()=>finishLoop(pick('Недостаточно замеров таймеров.','Not enough timer samples.'));
    const schedule=()=>{
      if(!current())return;
      if(!loopVisible()){finishLoop(pick('Остановлено.','Stopped.'));return;}
      const armedAt=performance.now();
      if(!Number.isFinite(armedAt) || armedAt<task.start || armedAt-task.start>=LOOP_MAX){unavailable();return;}
      const due=armedAt+LOOP_INTERVAL;
      task.timer=setTimeout(()=>{
        if(!current())return;
        if(!loopVisible()){finishLoop(pick('Остановлено.','Stopped.'));return;}
        const now=performance.now();
        if(!Number.isFinite(now) || now<armedAt || now-task.start>=LOOP_MAX){unavailable();return;}
        // Only lateness relative to the requested deadline; waiting for the
        // timer is not measured as work. Never catch up by queuing a burst.
        task.values.push(Math.max(0,now-due));
        if(task.values.length<LOOP_COUNT){schedule();return;}
        const d=task.values.sort((a,b)=>a-b);
        const median=(d[11]+d[12])/2,p95=d[Math.ceil(.95*LOOP_COUNT)-1];
        show('loop-result','median '+num.format(median)+' ms · p95 '+num.format(p95)+' ms · n='+LOOP_COUNT);
        finishLoop(pick('Замер таймеров завершён.','Timer measurement complete.'));
      },LOOP_INTERVAL);
    };
    task.deadline=setTimeout(()=>{if(current())unavailable();},LOOP_MAX);
    schedule();
  };
  by('loop-stop').onclick=e=>{if(loopTask)finishLoop(pick('Остановлено.','Stopped.'),e.detail===0);};
  const leave=()=>{if(scope){stop();by('status').textContent=pick('Остановлено.','Stopped.');}};
  return {setScope, reply, leave};
});
