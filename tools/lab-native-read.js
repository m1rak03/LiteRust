// Test-only, read-only receipt from the exact completed owned toolbar.
// No host IPC, timers, network, input, or product-state changes.
(() => {
  const panel=document.getElementById('performance-lab');
  if(document.readyState!=='complete'||document.hidden||!document.hasFocus()||
     !panel||panel.closest('[hidden],[inert]')||panelName!=='performance-lab'||
     state.private_mode||state.url!=='literust://performance-lab'||
     state.service_panel!=='performance-lab')return null;
  const el=id=>document.getElementById('lab-'+id);
  if(el('loop-status')?.textContent!=='Timer measurement complete.'||
     !el('stop')?.disabled||!el('loop-stop')?.disabled||
     document.querySelectorAll('#lab-history li').length!==1)return null;
  // Recheck the old receipt's textual snapshot. An unavailable field is
  // represented by null, never by copying its older numeric value.
  const keys=['frame-result','private','working','cpu','process','mem-coverage','cpu-coverage','loaded','unloaded','service','environment','history'];
  if(typeof window.fixtureLabTimerBaseline!=='string'||window.fixtureLabTimerBaseline.length>4096)return null;
  let previous;
  try{previous=JSON.parse(window.fixtureLabTimerBaseline);}catch{return null;}
  if(!Array.isArray(previous)||previous.length!==keys.length||
      !previous.every(v=>typeof v==='string'&&v.length<=512))return null;
  for(let i=0;i<keys.length;i++){
    const node=el(keys[i]);
    if(node&&node.textContent!=='—'&&node.textContent!==previous[i])return null;
  }
  const names={
    private_commit_mib:'private',sum_working_set_mib:'working',cpu_percent:'cpu',
    process_count:'process',memory_coverage:'mem-coverage',cpu_coverage:'cpu-coverage',
    environment:'environment',frame_intervals:'frame-result',timer_lateness:'loop-result'
  };
  const result={};
  for(const [key,id] of Object.entries(names)){
    const value=el(id)?.textContent??null;
    if(value!==null&&(typeof value!=='string'||value.length>128))return null;
    result[key]=value==='—'?null:value;
  }
  return result;
})()
