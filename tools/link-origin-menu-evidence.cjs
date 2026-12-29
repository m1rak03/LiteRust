'use strict';
// Negative-path observation only. Never output raw startup log text, error paths or provider labels.
const fs=require('node:fs'),path=require('node:path');
const maximum=65536;
const known=new Set(('armed install-started installed clock-closed gate-closed sender-mismatch missing-target '+
  'unreadable-flags not-main editable not-link unverified-source unreadable-target-uri ineligible-target '+
  'item-setup-failed append-failed appended').split(' '));
// Complete allowlist of the native observation fields. Never echo arbitrary
// values, labels, source/frame/link strings, or partial/malformed records.
const route=new Set(['replacement','popup','a','b','empty','blank','other','unreadable']);
function validFrame(key){
  const parts=key.split('/');
  if(parts.length!==6||parts[0]!=='frame-state')return false;
  return ['core','page','frame','link','editable'].every((name,i)=>{
    const field=parts[i+1],prefix=name+'=';
    if(!field.startsWith(prefix))return false;
    const v=field.slice(prefix.length);
    return name==='editable' ? v==='yes'||v==='no' : route.has(v)||(name==='link'&&v==='none');
  });
}
function summarizeStages(bytes){
  if(bytes.length>maximum)return 'invalid-observation';
  const out=[];
  for(const line of bytes.toString('utf8').split(/\r?\n/)){
    if(!line.startsWith('l22.menu/'))continue;
    const key=line.slice('l22.menu/'.length);
    if(out.length>=24||(!known.has(key)&&!validFrame(key)))return 'invalid-observation';
    out.push(key);
  }
  return out.length?out.join(','):'no-observation';
}
function fixtureStages(root){
  const file=path.join(root,'LiteRustBrowser','diagnostics','startup.log');
  let fd;
  try{
    if(fs.realpathSync.native(file)!==file||!fs.lstatSync(file).isFile())return 'unavailable';
    fd=fs.openSync(file,'r');const st=fs.fstatSync(fd);
    if(!st.isFile()||st.size>maximum)return 'unavailable';
    const b=Buffer.alloc(maximum+1);
    let n=0;while(n<b.length){const count=fs.readSync(fd,b,n,b.length-n,null);if(!count)break;n+=count;}
    return summarizeStages(b.subarray(0,n));
  }catch{return 'unavailable';}finally{if(fd!==undefined)fs.closeSync(fd);}
}
module.exports={summarizeStages,fixtureStages};
