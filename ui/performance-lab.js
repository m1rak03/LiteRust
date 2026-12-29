// Trusted toolbar only. No polling when closed; no website, disk, network or OS input.
(() => {
  'use strict';
  const by = id => document.getElementById('lab-' + id);
  const en = document.documentElement.lang === 'en';
  const pick = (ru, english) => en ? english : ru;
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
  const clear = () => names.forEach(k => by(k).textContent = na);
  let scope = null, next = 0, pending = null, run = null, last = null, baseline = null, initiator = null;
  let wake = 0, deadline = 0, frame = 0, frameTimeout = 0;
  const scoped = value => value && !value.private_mode && value.url === 'literust://performance-lab'
    && value.service_panel === 'performance-lab' && value.tabs?.[value.active]
    ? JSON.stringify([value.current_profile ?? '',value.current_workspace ?? 0,value.tabs[value.active].id]) : null;
  const stop = (restoreFocus=false) => {
    const owner=scope;
    const canRestore=()=>owner && scope===owner && scope===scoped(state) &&
      panelName==='performance-lab' && !document.hidden && document.hasFocus() &&
      !by('content').closest('[hidden],[inert]') && document.activeElement===by('stop');
    const target=restoreFocus && canRestore()?initiator:null;
    clearTimeout(wake); clearTimeout(deadline); cancelAnimationFrame(frame); clearTimeout(frameTimeout);
    frame = 0; pending = null; run = null; initiator=null;
    by('refresh').disabled = by('start').disabled = by('frames').disabled = false;
    // Move only the still-owned keyboard focus, before disabling Stop.
    if(target && canRestore())target.focus({preventScroll:true});
    by('stop').disabled = true;
  };
  const reset = () => {
    stop(); clear(); baseline = last = null; by('history').replaceChildren(); by('comparison').textContent = na;
    by('environment').textContent = na; by('status').textContent = ''; by('baseline').disabled = true;
    by('frame-result').textContent=na;
  };
  window.performanceLabScope = value => { const k = scoped(value); if(k !== scope){ scope = k; reset(); } };
  function request(){
    if(!scope || pending || document.hidden || !by('content').isConnected) return;
    const [,workspace,tab] = JSON.parse(scope);
    if(!run || run.done===0)initiator=run?by('start'):by('refresh');
    const request = ++next;
    pending = {request,workspace,tab}; by('refresh').disabled = by('start').disabled = by('frames').disabled = true; by('stop').disabled = false;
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
  window.performanceLabReply = p => {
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
    by('private').textContent=observed(s.private_bytes,s.memory_coverage,mem);
    by('working').textContent=observed(s.working_set_bytes,s.memory_coverage,mem);
    by('mem-coverage').textContent=coverage(s.memory_coverage);by('cpu-coverage').textContent=coverage(s.cpu_coverage);
    by('cpu').textContent=observed(s.cpu_percent,s.cpu_coverage,(n,lower)=>f(n,'%',lower));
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
  by('refresh').onclick=request;by('start').onclick=()=>{if(!scope || pending || run)return;run={done:0};request();};
  by('baseline').onclick=()=>{if(last?.complete){baseline=last;compare();}};
  by('stop').onclick=e=>finish(pick('Остановлено.','Stopped.'),e.detail===0);
  by('frames').onclick=()=>{
    if(!scope || run || pending || frame || document.hidden)return;
    initiator=by('frames');
    by('refresh').disabled=by('start').disabled=by('frames').disabled=true;by('stop').disabled=false;by('frame-result').textContent=na;
    by('status').textContent=pick('Наблюдение за кадрами этой панели…','Observing frames on this panel…');
    let prev=null;const d=[];
    const tick=t=>{if(!scope||document.hidden){finish(pick('Остановлено.','Stopped.'));return;}
      if(prev!==null)d.push(t-prev);prev=t;
      if(d.length<24){frame=requestAnimationFrame(tick);return;}
      d.sort((a,b)=>a-b);const median=(d[11]+d[12])/2, p95=d[22];
      by('frame-result').textContent='median '+num.format(median)+' ms · p95 '+num.format(p95)+' ms · n=24';
      finish(pick('Наблюдение завершено.','Observation complete.'));
    };
    frame=requestAnimationFrame(tick);frameTimeout=setTimeout(()=>finish(pick('Недостаточно видимых кадров.','Not enough visible frames.')),3000);
  };
  const leave=()=>{if(scope){stop();by('status').textContent=pick('Остановлено.','Stopped.');}};
  document.addEventListener('visibilitychange',()=>{if(document.hidden)leave();});window.addEventListener('blur',leave);window.addEventListener('pagehide',leave);
  document.getElementById('open-performance-lab').onclick=()=>send('show_performance_lab');
  by('refresh').textContent=pick('Измерить сейчас','Measure now');
})();
