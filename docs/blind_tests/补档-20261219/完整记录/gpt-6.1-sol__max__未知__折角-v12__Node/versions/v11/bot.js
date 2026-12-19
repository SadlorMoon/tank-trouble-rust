'use strict';
const readline=require('node:readline');
const routes=require('./switch-policy.json');
let active=null, use=null;
function choose(o){
 const me=o.tanks.find(t=>t.id===o.my_id);
 if(o.tanks.length<=2)return o.mode==='item'?'item':'duel';
 const allied=me?.team!=null&&o.tanks.some(t=>t.id!==me.id&&t.team===me.team);
 return allied?'team':'ffa';
}
const rl=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
rl.on('line',line=>{
 if(!line)return;
 const o=JSON.parse(line);
 if(o.type==='end'){rl.close();return;}
 if(o.type!=='tick')return;
 const policy=choose(o);
 if(policy!==active){
   active=policy;
   use=require('./policy-'+routes[policy]+'/brain.js').decide;
 }
 process.stdout.write(JSON.stringify(use(o,line))+'\n');
});
