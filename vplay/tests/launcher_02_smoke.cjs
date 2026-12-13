// Native Windows CMD launcher, restricted PATH, actual localhost response.
'use strict';
const fs=require('node:fs/promises'),path=require('node:path'),assert=require('node:assert/strict'),crypto=require('node:crypto');
const {spawn}=require('node:child_process');
const http=require('node:http');
const root=path.resolve(__dirname,'../..');
const dir=process.env.VPLAY_PACKAGE_DIR||path.join(root,'outputs/99_临时测试/vplay-0.2/portable');
const output=process.env.VPLAY_LAUNCH_REPORT||path.join(root,'outputs/99_临时测试/vplay-0.2/LAUNCHER_SMOKE.json');
const get=(url,headers={})=>new Promise((resolve,reject)=>{http.get(url,{headers,agent:false},response=>{const chunks=[];response.on('data',chunk=>chunks.push(chunk));response.on('end',()=>resolve({status:response.statusCode,text:Buffer.concat(chunks).toString('utf8')}));response.on('error',reject);}).on('error',reject);});
async function main(){
 const launcher=path.join(dir,'启动V-Play.cmd'),exe=path.join(dir,'junqi-play.exe');await fs.access(launcher);await fs.access(exe);
 const system=process.env.SystemRoot||'C:/Windows';
 let serverPid=null;
 const proc=spawn(path.join(system,'System32/cmd.exe'),['/d','/s','/c',`""${launcher}" --no-open"`],{cwd:dir,windowsHide:true,windowsVerbatimArguments:true,env:{...process.env,PATH:path.join(system,'System32'),CARGO_HOME:'',RUSTUP_HOME:'',NODE_PATH:'',PYTHONPATH:''}});
 try{
  const url=await new Promise((resolve,reject)=>{let raw='',stderr='';const timer=setTimeout(()=>reject(Error('CMD启动超时：'+stderr)),15000);proc.stdout.on('data',b=>{raw+=b.toString();const pid=/PROCESS_ID=(\d+)/.exec(raw);if(pid)serverPid=Number(pid[1]);const m=raw.match(/LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/);if(m){clearTimeout(timer);assert.match(raw,/V-Play 0\.2/);assert.ok(serverPid>0);resolve(m[1]);}});proc.stderr.on('data',b=>stderr+=b.toString());proc.on('error',reject);proc.on('exit',code=>{clearTimeout(timer);reject(Error(`CMD提前退出${code}: ${raw} ${stderr}`));});});
  const response=await get(url);assert.equal(response.status,200);const html=response.text;assert.match(html,/V-PLAY 0\.2/);
  const token=/name="vplay-token" content="([0-9a-f]+)"/.exec(html)[1];
  const state=JSON.parse((await get(url+'api/state',{'X-VPlay-Token':token})).text);assert.equal(state.layout.positions.length,129);
  const script=await get(url+'analysis.js');assert.equal(script.status,200);assert.ok(script.text.includes('AnalysisPanel'));
  const sha=crypto.createHash('sha256').update(await fs.readFile(exe)).digest('hex');
  const report={passed:true,launcher,executable:exe,executable_sha256:sha,control:'native cmd.exe /d /s /c + --no-open; recorded own CMD/server PIDs only',path_only_windows_system32:true,http_status:response.status,visible_positions:129,default_browser_auto_open_not_exercised:true,user_acceptance:'pending'};
  await fs.mkdir(path.dirname(output),{recursive:true});await fs.writeFile(output,JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report));
 }finally{if(serverPid){try{process.kill(serverPid);}catch(error){if(error.code!=='ESRCH')throw error;}}if(proc.exitCode===null)proc.kill();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
