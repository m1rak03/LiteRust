'use strict';
// Negative-path observation only. Never output raw startup log text, error paths or provider labels.
const fs=require('node:fs'),path=require('node:path');
const maximum=65536;
const known=new Set(('armed install-started installed clock-closed gate-closed sender-mismatch missing-target '+
  'unreadable-flags not-main editable not-link unverified-source unreadable-target-uri ineligible-target '+
  'item-setup-failed append-failed appended').split(' '));
function summarizeStages(bytes){
  if(bytes.length>maximum)return 'invalid-observation';
  const out=[];
  for(const line of bytes.toString('utf8').split(/\r?\n/)){
    if(!line.startsWith('l22.menu/'))continue;
    const key=line.slice('l22.menu/'.length);
    if(out.length>=24||!known.has(key))return 'invalid-observation';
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
