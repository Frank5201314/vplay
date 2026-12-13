// Real V-Play 0.2 Microsoft Edge workflow. No static preview or synthetic metrics.
'use strict';
const fs=require('node:fs/promises'),path=require('node:path'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process'),{performance}=require('node:perf_hooks');
const {chromium}=require(process.env.VPLAY_PLAYWRIGHT||'playwright');
const root=path.resolve(__dirname,'../..'),out=process.env.VPLAY_OUTPUT||path.join(root,'outputs/99_临时测试/vplay-0.2');
const exe=process.env.VPLAY_EXE||path.join(root,'target/debug/junqi-play.exe'),boardPath=process.env.VPLAY_BOARD||path.join(root,'data/vplay-board.json');
const fullFixture=process.env.VPLAY_FULL_FIXTURE||[path.join(root,'outputs/00_当前版本/portable/示例/完整示例布阵.json'),path.join(root,'outputs/90_历史版本/vplay-0.1.1-8837a9a/portable/示例/完整示例布阵.json'),path.join(root,'outputs/00_当前版本/portable/示例/分析固定局面/PERF100.json')].find(file=>require('node:fs').existsSync(file));
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const unwrap=raw=>raw&&Object.hasOwn(raw,'analysis')?raw.analysis:raw;
const pair=(a,b)=>a<b?`${a}:${b}`:`${b}:${a}`;
const semantic=r=>({analysis_version:r.analysis_version,evaluation_version:r.evaluation_version,parameters:r.parameters,status:r.status,stop_reason:r.stop_reason,completed_depth:r.completed_depth,working_depth:r.working_depth,stats:r.stats,baseline:r.baseline,candidates:r.candidates,root_scores:r.root_scores,blocked:r.blocked,coverage:r.coverage});
async function main(){
 await fs.mkdir(out,{recursive:true});
 const checks=[],pageErrors=[],consoleErrors=[],external=[],performanceTargets=[];
 let proc,browser,page,url,token,report;
 async function launch(){
  proc=spawn(exe,['--board',boardPath,'--no-open'],{cwd:root,windowsHide:true,env:{...process.env,PATH:path.join(process.env.SystemRoot||'C:/Windows','System32'),CARGO_HOME:'',RUSTUP_HOME:'',NODE_PATH:'',PYTHONPATH:''}});
  url=await new Promise((resolve,reject)=>{let text='';const timer=setTimeout(()=>reject(Error('Rust启动超时')),15000);proc.stdout.on('data',b=>{text+=b.toString();const match=text.match(/LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/);if(match){clearTimeout(timer);resolve(match[1]);}});proc.on('error',reject);proc.on('exit',code=>{clearTimeout(timer);reject(Error(`Rust退出${code}: ${text}`));});});
 }
 async function api(endpoint,body){
  const response=await fetch(url+endpoint,{method:body?'POST':'GET',headers:{'X-VPlay-Token':token,...(body?{'Content-Type':'application/json'}:{})},...(body?{body:JSON.stringify(body)}:{})});
  const value=await response.json();if(!response.ok)throw Error(value.error||`HTTP ${response.status}`);return value;
 }
 async function waitDone(id){
  const deadline=performance.now()+45000;
  while(performance.now()<deadline){const current=unwrap(await api('api/analysis'));if(current?.id===id&&current.status!=='running')return current;await delay(40);}
  throw Error(`真实分析${id}未在45秒内停止`);
 }
 async function waitUi(r){
  await page.waitForFunction(({nodes,status})=>document.getElementById('analysis-nodes').textContent===String(nodes)&&document.getElementById('analysis-status').dataset.status===status,{nodes:r.stats.search_nodes,status:r.status});
 }
 async function chooseOrder(order=[0,1,2,3]){
  const standard=page.locator('#analysis-standard-rules');
  if(await standard.isEnabled())await standard.uncheck();
  for(let i=0;i<4;i++)await page.locator(`#analysis-order-${i}`).selectOption(String(order[i]));
 }
 async function begin(depth,budget=20000){
  await page.locator('#analysis-depth').selectOption(String(depth));await page.locator('#analysis-budget').fill(String(budget));
  const reply=page.waitForResponse(response=>{if(!response.url().endsWith('/api/command'))return false;try{return response.request().postDataJSON()?.op==='analysis_start';}catch{return false;}});
  await page.locator('#analysis-start').click();const response=await reply;assert.ok(response.ok(),await response.text());return unwrap(await response.json());
 }
 async function analyze(depth,budget=20000){const started=await begin(depth,budget),done=await waitDone(started.id);await waitUi(done);return done;}
 async function readState(){return api('api/state');}
 async function newByApi(pieces){
  const current=await readState();await api('api/command',{revision:current.revision,op:'new',pieces,rules:current.rules,accepted:true});
  await page.reload();await page.locator('[data-node-id]').first().waitFor();await chooseOrder();
 }
 async function clickCandidate(action){
  let button=page.locator(`#analysis-candidates [data-analysis-from="${action.from}"][data-analysis-to="${action.to}"]`).first();
  if(!await button.count()){
   await page.locator('#analysis-other-details').evaluate(e=>{e.open=true;});
   button=page.locator(`#analysis-other-candidates [data-analysis-from="${action.from}"][data-analysis-to="${action.to}"]`).first();
  }
  await button.click();return button;
 }
 async function openPressureBreakdown(candidate){
  const button=await clickCandidate(candidate.action),card=button.locator('..');
  await card.locator('details').evaluate(element=>{element.open=true;});
  for(const [label,score] of [['战术压制',candidate.breakdown.tactical_pressure??0],['中央控制',candidate.breakdown.center_control??0]]){
    const row=card.locator('.analysis-breakdown > div').filter({has:page.locator('dt',{hasText:label})});
    assert.equal(await row.locator('dd').innerText(),score>0?`+${score}`:String(score));
  }
  return card;
 }
 async function download(buttonId,name){
  const waiter=page.waitForEvent('download');await page.locator('#'+buttonId).click();const download=await waiter,file=path.join(out,name);await download.saveAs(file);return file;
 }
 try{
  await launch();browser=await chromium.launch({channel:'msedge',headless:true});
  const context=await browser.newContext({viewport:{width:1920,height:1080},acceptDownloads:true});page=await context.newPage();page.setDefaultTimeout(15000);
  page.on('dialog',dialog=>dialog.accept());page.on('pageerror',error=>pageErrors.push(error.message));
  page.on('console',message=>{if(message.type()==='error')consoleErrors.push({text:message.text(),location:message.location()});});
  page.on('request',request=>{if(!request.url().startsWith(url)&&!request.url().startsWith('blob:')&&!request.url().startsWith('data:'))external.push(request.url());});
  await page.goto(url);await page.locator('[data-node-id]').first().waitFor();assert.equal(await page.locator('[data-node-id]').count(),129);
  token=await page.locator('meta[name=vplay-token]').getAttribute('content');
  const sourceBoard=JSON.parse(await fs.readFile(boardPath,'utf8')),id=(x,y)=>sourceBoard.nodes.find(node=>node.x===x&&node.y===y).id;
  const node=(x,y)=>page.locator(`[data-node-id="${id(x,y)}"]`);
  if(sourceBoard.seats){
    for(const {id,name,color} of sourceBoard.seats){
      const button=page.locator(`[data-seat="${id}"]`);
      assert.equal(await button.textContent(),name);
      const rgb=color.slice(1).match(/../g).map(channel=>parseInt(channel,16)).join(', ');
      assert.equal(await button.evaluate(element=>getComputedStyle(element).borderLeftColor),`rgb(${rgb})`);
      assert.equal(await page.locator(`#analysis-order-0 option[value="${id}"]`).textContent(),name);
    }
    checks.push('座位按钮颜色、座位名称与分析顺序选项来自 v3 棋盘数据');
  }
  for(let i=0;i<4;i++)assert.equal(await page.locator(`#analysis-order-${i}`).inputValue(),'');
  await page.locator('.analysis-fixtures').evaluate(e=>{e.open=true;});await page.locator('#analysis-fixture').selectOption('F02');await page.locator('#analysis-fixture-load').click();
  await page.locator('#analysis-message').filter({hasText:'勾选'}).waitFor();assert.equal((await readState()).has_session,false);
  checks.push('行动顺序初始四项均为空；固定题目未经实验配置同意不能载入');
  await page.locator('#accept').check();await page.locator('#analysis-fixture-load').click();await page.locator('#message').filter({hasText:'已载入人工已知身份题目 F02'}).waitFor();
  if(sourceBoard.seats){
    const {node,seat}=((await readState()).pieces)[0];
    const color=sourceBoard.seats.find(entry=>entry.id===seat).color;
    assert.equal(await page.locator(`[data-node-id="${node}"] .piece`).getAttribute('fill'),color);
  }
  for(let i=0;i<4;i++)assert.equal(await page.locator(`#analysis-order-${i}`).inputValue(),'');
  await page.locator('#analysis-start').click();await page.locator('#analysis-message').filter({hasText:'明确选择'}).waitFor();
  await page.locator('#analysis-fixture-order').click();for(let i=0;i<4;i++)assert.equal(await page.locator(`#analysis-order-${i}`).inputValue(),String(i));
  checks.push('F02通过真实Rust new载入，仍须明确采用题目顺序；未选顺序启动被拒绝');
  const one=await analyze(1);assert.equal(one.completed_depth,1);assert.equal(one.evaluation_version,'open-center-pressure-v2');
  const shallowTrap=one.root_scores.find(candidate=>candidate.action.from===5&&candidate.action.to===7);assert.ok(shallowTrap);assert.equal(shallowTrap.immediate_gain,130);
  assert.equal(shallowTrap.pv.length,1);assert.equal(shallowTrap.counter_capture.searched_enemy_reply,false);
  assert.ok(shallowTrap.breakdown.tactical_pressure<0);
  assert.notDeepEqual([one.candidates[0].action.from,one.candidates[0].action.to],[5,7]);
  assert.match(await page.locator('#analysis-candidates').innerText(),/尚未搜索到敌方应手/);
  const shallowCard=await openPressureBreakdown(shallowTrap);assert.match(await shallowCard.innerText(),/本步子力收益 \+130.*尚未搜索到敌方应手/);
  await page.locator('#analysis-other-details').evaluate(element=>{element.open=false;});
  await fs.writeFile(path.join(out,'F02-深度1-实际计算.json'),JSON.stringify(one,null,2));
  checks.push('F02深度1由新版评价把+130吃子诱饵排在首选之外；该候选仅有首步PV，并如实显示尚未搜索敌方应手');
  const two=await analyze(2);assert.equal(two.completed_depth,2);assert.ok(!two.candidates.some(candidate=>candidate.action.from===5&&candidate.action.to===7),'诱饵不得入安全前三');
  const trap=two.root_scores.find(candidate=>candidate.action.from===5&&candidate.action.to===7);assert.ok(trap,'全体已算候选必须保留诱饵证据');
  assert.equal(trap.immediate_gain,130);assert.equal(trap.counter_capture.loss,600);assert.equal(trap.counter_capture.searched_enemy_reply,true);
  assert.ok(trap.pv.some(step=>step.action.from===9&&step.action.to===7&&step.losses.some(loss=>loss.piece==='师长'&&loss.value===600)));
  for(const candidate of two.root_scores){const b=candidate.breakdown;assert.equal(b.material+b.rail_mobility+b.cooperation+b.camps+(b.tactical_pressure??0)+(b.center_control??0),b.total);assert.equal(b.total,candidate.score);}
  assert.ok(two.stats.search_nodes>0&&two.stats.search_nodes<=20000);assert.ok(two.stats.domain_transitions>0&&two.stats.feature_movegen_calls>0);assert.ok(Number.isFinite(two.elapsed_ms)&&two.elapsed_ms>0);
  await fs.writeFile(path.join(out,'F02-深度2-实际计算.json'),JSON.stringify(two,null,2));
  await page.screenshot({path:path.join(out,'01-F02深度2-真实计算-Edge.png'),fullPage:true});
  checks.push('F02深度2避开诱饵；实际主变化记录排长+130、师长被反吃-600；前三分项与叶分逐项相符');
  const trapCard=await openPressureBreakdown(trap);
  assert.match(await trapCard.innerText(),/排长/);assert.match(await trapCard.innerText(),/130/);assert.match(await trapCard.innerText(),/600/);
  await trapCard.evaluate(element=>{const panel=element.closest('.history-panel');panel.scrollTop+=element.getBoundingClientRect().top-panel.getBoundingClientRect().top-35;});
  await page.waitForTimeout(60);
  await fs.writeFile(path.join(out,'02-截图滚动位置.json'),JSON.stringify(await trapCard.evaluate(element=>{const panel=element.closest('.history-panel');return {panel:{top:panel.getBoundingClientRect().top,scrollTop:panel.scrollTop,scrollHeight:panel.scrollHeight,clientHeight:panel.clientHeight},card:{top:element.getBoundingClientRect().top,bottom:element.getBoundingClientRect().bottom},bodyHeight:document.body.scrollHeight,viewport:innerHeight};}),null,2));
  await page.screenshot({path:path.join(out,'02-诱饵反吃明细与真实线路-Edge.png'),fullPage:false});
  checks.push('未入前三的实际风险候选可展开查看并高亮原有铁路；不是只展示安全推荐');
  const again=await analyze(2);assert.deepEqual(semantic(again),semantic(two));checks.push('同一F02局面、顺序、深度和预算的排名、PV、分项、节点和统计可复现（耗时不要求相同）');
  const deep=await analyze(6,1000);assert.equal(deep.parameters.max_depth,6);assert.equal(deep.evaluation_version,'open-center-pressure-v2');
  assert.ok(deep.stats.search_nodes>0&&deep.stats.search_nodes<=1000);
  assert.ok(deep.completed_depth<=deep.working_depth&&deep.working_depth<=6);
  checks.push('新版报告的压制与中央控制分项和界面数值相符；真实界面可提交目标深度6并遵守1000节点预算');

  // A real central railway path includes the invisible calculation support IDs.
  const supportPieces=[{node:id(6,6),seat:0,piece:'军长'},{node:id(10,6),seat:1,piece:'排长'},{node:id(8,12),seat:1,piece:'营长'},{node:id(8,14),seat:2,piece:'排长'},{node:id(2,8),seat:3,piece:'连长'}];
  await newByApi(supportPieces);token=await page.locator('meta[name=vplay-token]').getAttribute('content');const support=await analyze(2);
  const candidate=support.root_scores.find(candidate=>candidate.action.from===id(6,6)&&candidate.action.to===id(10,6)&&candidate.action.kind==='rail');assert.ok(candidate);
  const profile=await readState(),hidden=new Set(profile.layout.internal_nodes.map(node=>node.node_id));assert.ok(candidate.action.path.some(node=>hidden.has(node)));
  const before=await api('api/save'),beforeRevision=profile.revision;await clickCandidate(candidate.action);
  assert.deepEqual(await api('api/save'),before);assert.equal((await readState()).revision,beforeRevision);
  const pathPairs=[...new Set(candidate.action.path.slice(1).map((to,i)=>pair(candidate.action.path[i],to)))].sort();
  const visiblePairs=(await page.locator('.analysis-route[data-source-edges]').evaluateAll(elements=>elements.flatMap(element=>element.dataset.sourceEdges.split(' '))));
  assert.deepEqual([...new Set(visiblePairs)].sort(),pathPairs);assert.equal(await page.locator('.analysis-source').count(),1);assert.equal(await page.locator('.analysis-target').count(),1);
  checks.push('中央铁路验证路径经过内部support节点；SVG高亮源边集合完整一致，点击不改棋局JSON、revision或历史');
  await page.screenshot({path:path.join(out,'03-中央铁路验证路径-Edge.png'),fullPage:true});
  await page.locator('.analysis-evidence').evaluate(e=>{e.open=true;});const analysisFile=await download('analysis-export','实际导出分析.json'),exported=JSON.parse(await fs.readFile(analysisFile,'utf8'));
  assert.equal(exported.format,'junqi-open-analysis');assert.equal(exported.analysis.id,support.id);assert.deepEqual(exported.analysis.candidates,support.candidates);checks.push('真实下载独立分析JSON，含实际指标、候选和路径，不覆盖棋局文件');
  await page.locator('[data-seat="1"]').click();assert.equal(await page.locator('.analysis-route').count(),0);assert.equal(await page.locator('#analysis-nodes').innerText(),'—');assert.equal(await page.locator('#analysis-export').isDisabled(),true);checks.push('切换行动方立即清除旧分析和路径');

  // These setups use the actual Rust API; analysis itself is always started by UI.
  const helpers=[{node:id(8,12),seat:1,piece:'团长'},{node:id(8,14),seat:2,piece:'排长'},{node:id(2,8),seat:3,piece:'连长'}];
  await newByApi([{node:5,seat:0,piece:'师长'},{node:7,seat:1,piece:'师长'},...helpers]);const equal=await analyze(1);assert.ok(equal.blocked.some(branch=>branch.field==='equal_rank_both_die'));
  await page.locator('#analysis-blocked-details').evaluate(e=>{e.open=true;});assert.match(await page.locator('#analysis-blocked').innerText(),/equal_rank_both_die/);checks.push('即使原手工配置同级有实验默认值，分析仍显示同级规则阻塞并停止该候选评分');
  await newByApi([{node:0,seat:0,piece:'军长'},{node:1,seat:1,piece:'军旗'},...helpers]);const flag=await analyze(1);assert.ok(flag.blocked.some(branch=>/flag|defeat/.test(branch.field)));checks.push('吃旗与终局未裁定分支明确阻塞，不伪造胜利分或胜率');

  // Real cancellation on a full 100-piece position, with a clock measured outside UI.
  await page.locator('#load').setInputFiles(fullFixture);await page.locator('#message').filter({hasText:'完整重放并加载'}).waitFor();await page.locator('[data-seat="0"]').click();await chooseOrder();
  const originalFull=await api('api/save');
  if(originalFull.rules.allow_multiple_arcs){
   // Preserve the old save and test the new boundary before explicitly choosing
   // the permitted subset through real UI. Never silently rewrite the fixture.
   await page.locator('#analysis-depth').selectOption('4');await page.locator('#analysis-budget').fill('100000');
   const rejected=page.waitForResponse(response=>{if(!response.url().endsWith('/api/command'))return false;try{return response.request().postDataJSON()?.op==='analysis_start';}catch{return false;}});
   await page.locator('#analysis-start').click();const rejectedResponse=await rejected;assert.equal(rejectedResponse.status(),400);assert.match(await rejectedResponse.text(),/UnresolvedRule\(allow_multiple_arcs\)/);
   await page.locator('#analysis-message').filter({hasText:'多段弧线规则尚未确认'}).waitFor();assert.deepEqual(await api('api/save'),originalFull);
   await page.locator('#edit').click();await page.locator('#show-rules').click();await page.locator('#arcs').selectOption('false');await page.locator('#accept').check();await page.locator('#start').click();await page.locator('#message').filter({hasText:'已开始操作'}).waitFor();await chooseOrder();
   assert.equal((await readState()).rules.allow_multiple_arcs,false);
   checks.push('旧版多弧线实验存档可加载且原样保留，分析明确拒绝；玩家通过真实界面显式选择仅一次弧线后新开人工局面，软件未静默改规则');
  }
  const running=await begin(4,100000);assert.equal(running.status,'running','必须在真实运行任务中检验停止');
  const stopReply=page.waitForResponse(response=>{if(!response.url().endsWith('/api/command'))return false;try{return response.request().postDataJSON()?.op==='analysis_stop';}catch{return false;}});
  const stopAt=performance.now();await page.locator('#analysis-stop').click();const stopResponse=await stopReply;assert.ok(stopResponse.ok());const stopped=await waitDone(running.id);await waitUi(stopped);
  const stopMs=performance.now()-stopAt;assert.equal(stopped.status,'cancelled');performanceTargets.push({name:'实际Edge停止响应',elapsed_ms:stopMs,target_ms:200,passed:stopMs<=200});
  await fs.writeFile(path.join(out,'真实停止任务.json'),JSON.stringify({stop_ms:stopMs,report:stopped},null,2));checks.push('100子真实搜索任务点击停止并报告cancelled，未完成深度不混入候选；停止耗时真实记录');

  // Preserve 0.1.1's manual-operation chain with actual mouse clicks and downloads.
  await page.locator('#edit').click();await page.locator('#clear').click();
  async function place(seat,piece,x,y){
    const seatButton=page.locator(`[data-seat="${seat}"]`);
    const name=await seatButton.innerText();
    await seatButton.click();await page.locator(`[data-piece="${piece}"]`).click();await node(x,y).click();
    await page.locator('#message').filter({hasText:`已在 (${x},${y}) 放置${name.replace(/^座位 /,'座位')} ${piece}`}).waitFor();
  }
  for(const piece of [[0,'军长',6,4],[1,'连长',6,5],[1,'师长',6,6],[2,'炸弹',10,5],[3,'排长',11,6],[0,'工兵',1,6],[0,'连长',8,2]])await place(...piece);
  await page.locator('#accept').check();await page.locator('[data-seat="0"]').click();await page.locator('#start').click();await page.locator('#message').filter({hasText:'已开始操作'}).waitFor();
  async function move(from,to,step){await node(...from).click();await page.locator('#message').filter({hasText:'合法目的地'}).waitFor();await node(...to).click();await page.locator('#step').filter({hasText:`${step} / ${step}`}).waitFor();}
  await move([8,2],[8,3],1);await move([1,6],[4,6],2);
  await node(6,4).click();await page.locator('#message').filter({hasText:'合法目的地'}).waitFor();await node(15,7).click();await page.locator('#message').filter({hasText:'非法走法'}).waitFor();assert.equal(await page.locator('#step').innerText(),'2 / 2');
  await node(6,5).click();await page.locator('#step').filter({hasText:'3 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),6);
  await page.locator('#undo').click();await page.locator('#step').filter({hasText:'2 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),7);
  await page.locator('#redo').click();await page.locator('#step').filter({hasText:'3 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),6);await move([6,5],[6,6],4);
  const savedFile=await download('save','旧操作链回归棋局.json'),saved=JSON.parse(await fs.readFile(savedFile,'utf8'));assert.equal(saved.actions.length,4);
  await page.locator('#load').setInputFiles(savedFile);await page.locator('#message').filter({hasText:'完整重放并加载'}).waitFor();assert.deepEqual(await api('api/save'),saved);
  await page.locator('#first').click();await page.locator('#step').filter({hasText:'0 / 4'}).waitFor();for(let i=1;i<=4;i++){await page.locator('#next').click();await page.locator('#step').filter({hasText:`${i} / 4`}).waitFor();}
  checks.push('旧操作链实际鼠标回归：四家摆棋、公路/铁路移动、确定战果吃子、非法拦截、撤销重做、JSON下载/加载一致、四步复盘');
  assert.equal(await page.locator('.analysis-route').count(),0);checks.push('摆棋、走棋和复盘改变局面后旧分析线路均失效');

  await page.setViewportSize({width:1280,height:800});assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const hitboxes=await page.locator('[data-node-id] .hit').evaluateAll(elements=>elements.map(element=>{const rect=element.getBoundingClientRect();return {x:rect.x,y:rect.y,w:rect.width,h:rect.height};}));
  for(let i=0;i<hitboxes.length;i++)for(let j=0;j<i;j++){const a=hitboxes[i],b=hitboxes[j];assert.ok(!(a.x<b.x+b.w&&a.x+a.w>b.x&&a.y<b.y+b.h&&a.y+a.h>b.y),'129棋位点击区不应重叠');}
  await page.screenshot({path:path.join(out,'04-1280小窗口实际布局-Edge.png'),fullPage:true});checks.push('1920×1080与1280×800实际页面；小窗口无全局横向溢出、129个落点不重叠');
  assert.deepEqual(pageErrors,[]);assert.deepEqual(external,[]);assert.ok(!consoleErrors.some(error=>/Content Security Policy|Refused to/.test(error.text)));
  report={browser:'Microsoft Edge',version:browser.version(),channel:'msedge',control:'Playwright JavaScript API / installed Microsoft Edge',headless:true,static_preview:false,executable:exe,viewports:[[1920,1080],[1280,800]],checks,page_errors:pageErrors,console_errors:consoleErrors,external_requests:external,performance_targets:performanceTargets,api_assisted_setups:['中央support路径','未决同级','未决吃旗'],functional_checks_passed:true,user_acceptance:'pending_after_delivery'};
  await fs.writeFile(path.join(out,'EDGE_02_REPORT.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report,null,2));
 }catch(error){
  const failure={checks,page_errors:pageErrors,console_errors:consoleErrors,external_requests:external,performance_targets:performanceTargets,functional_checks_passed:false,error:error.stack};
  if(page)try{await page.screenshot({path:path.join(out,'FAILURE-实际Edge.png'),fullPage:true});}catch{}
  await fs.writeFile(path.join(out,'EDGE_02_FAILURE.json'),JSON.stringify(failure,null,2));throw error;
 }finally{if(browser)await browser.close();if(proc)proc.kill();}
}
main().catch(error=>{console.error(error);process.exitCode=1;});
