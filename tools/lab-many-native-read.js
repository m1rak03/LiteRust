// Fixed, read-only allowlist on the still-owned native Lab toolbar.
function(tab) {
  const panel=document.getElementById('performance-lab'),el=id=>document.getElementById('lab-'+id);
  if(document.readyState!=='complete'||document.hidden||!document.hasFocus()||
     !panel||panel.closest('[hidden],[inert]')||panelName!=='performance-lab'||state.private_mode||
     state.current_workspace!==0||state.url!=='literust://performance-lab'||state.service_panel!=='performance-lab'||
     state.tabs.length!==24||state.tabs[state.active]?.id!==tab||
     el('status')?.textContent!=='Measurement complete.'||!el('stop')?.disabled||!el('loop-stop')?.disabled||
     el('refresh')?.disabled||el('baseline')?.disabled||el('loop-status')?.textContent!==''||
     el('loaded')?.textContent!=='23'||el('unloaded')?.textContent!=='0'||el('service')?.textContent!=='1'||
     el('frame-result')?.textContent!=='—'||el('loop-result')?.textContent!=='—'||
     document.querySelectorAll('#lab-history li').length!==1)return null;
  const names={private_commit_mib:'private',sum_working_set_mib:'working',cpu_percent:'cpu',process_count:'process',
    memory_coverage:'mem-coverage',cpu_coverage:'cpu-coverage',environment:'environment',
    frame_intervals:'frame-result',timer_lateness:'loop-result'};
  return Object.fromEntries(Object.entries(names).map(([key,id])=>[key,el(id)?.textContent??null]));
}
