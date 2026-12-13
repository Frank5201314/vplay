// Independent real-Edge measurement of the separately frozen 100-piece fixture.
// Does not replace the random-100 blocked report or the original 15 workflow checks.
'use strict';
const fs=require('node:fs/promises'),path=require('node:path'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process'),{performance}=require('node:perf_hooks');
const {chromium}=require(process.env.VPLAY_PLAYWRIGHT||'playwright');
const root=path.resolve(__dirname,'../..'),out=process.env.VPLAY_OUTPUT||path.join(root,'outputs/99_临时测试/vplay-0.2');
const exe=process.env.VPLAY_EXE||path.join(root,'target/release/junqi-play.exe'),boardPath=process.env.VPLAY_BOARD||path.join(root,'data/vplay-board.json');
const fixturePath=path.join(root,'tests/fixtures/open-analysis-performance/perf_100_confirmed.json');
const unwrap=raw=>raw&&Object.hasOwn(raw,'analysis')?raw.analysis:raw;
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const semantic=r=>({analysis_version:r.analysis_version,evaluation_version:r.evaluation_version,parameters:r.parameters,status:r.status,stop_reason:r.stop_reason,completed_depth:r.completed_depth,working_depth:r.working_depth,classified_depth:r.classified_depth,last_scored_depth:r.last_scored_depth,stats:r.stats,baseline:r.baseline,candidates:r.candidates,root_scores:r.root_scores,blocked:r.blocked,coverage:r.coverage});
async function main(){
 await fs.mkdir(out,{recursive:true});
 const pageErrors=[],consoleErrors=[],external=[],runs=[],checks=[];let proc,browser,page,url,token;
 const fixtureBytes=await fs.readFile(fixturePath),fixture=JSON.parse(fixtureBytes.toString('utf8').replace(/^\uFEFF/,''));
 assert.equal(fixture.initial_pieces.length,100);
 async function api(endpoint,body){const response=await fetch(url+endpoint,{method:body?'POST':'GET',headers:{'X-VPlay-Token':token,...(body?{'Content-Type':'application/json'}:{})},...(body?{body:JSON.stringify(body)}:{})});const value=await response.json();if(!response.ok)throw Error(value.error||`HTTP ${response.status}`);return value;}
 try{
  proc=spawn(exe,['--board',boardPath,'--no-open'],{cwd:root,windowsHide:true,env:{...process.env,PATH:path.join(process.env.SystemRoot||'C:/Windows','System32'),CARGO_HOME:'',RUSTUP_HOME:'',NODE_PATH:'',PYTHONPATH:''}});
  url=await new Promise((resolve,reject)=>{let text='';const timer=setTimeout(()=>reject(Error('Rust启动超时')),15000);proc.stdout.on('data',buffer=>{text+=buffer.toString();const match=text.match(/LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/);if(match){clearTimeout(timer);resolve(match[1]);}});proc.on('error',reject);proc.on('exit',code=>{clearTimeout(timer);reject(Error(`Rust退出${code}: ${text}`));});});
  browser=await chromium.launch({channel:'msedge',headless:true});const context=await browser.newContext({viewport:{width:1920,height:1080},acceptDownloads:true});page=await context.newPage();page.setDefaultTimeout(15000);
  page.on('pageerror',error=>pageErrors.push(error.message));page.on('console',message=>{if(message.type()==='error')consoleErrors.push({text:message.text(),location:message.location()});});page.on('request',request=>{if(!request.url().startsWith(url)&&!request.url().startsWith('blob:')&&!request.url().startsWith('data:'))external.push(request.url());});
  await page.goto(url);await page.locator('[data-node-id]').first().waitFor();token=await page.locator('meta[name=vplay-token]').getAttribute('content');
  // Data import uses the real local Rust command and its normal consent/validation contract.
  await page.locator('#accept').check();
  await page.evaluate(async pieces=>{const bridge=window.VPlayBridge;await bridge.command({op:'new',pieces,rules:bridge.getSnapshot().state.rules,accepted:true});},fixture.initial_pieces);
  await page.reload();await page.locator('[data-node-id]').first().waitFor();assert.equal(await page.locator('.piece').count(),100);
  const state=await api('api/state');assert.equal(state.pieces.length,100);for(let seat=0;seat<4;seat++)assert.equal(state.pieces.filter(piece=>piece.seat===seat).length,25);
  assert.equal(await page.locator('[data-node-id]').count(),129);checks.push('单列固定性能局面经真实Rust new加载，实际渲染100子、四家各25子与129落点');
  await page.locator('#analysis-configured-contacts').check();
  await page.locator('#analysis-commander-policy').selectOption('true');
  for(let i=0;i<4;i++){assert.equal(await page.locator(`#analysis-order-${i}`).inputValue(),'');await page.locator(`#analysis-order-${i}`).selectOption(String(fixture.analysis_order[i]));}
  await page.locator('#analysis-depth').selectOption(String(fixture.max_depth));await page.locator('#analysis-budget').fill(String(fixture.node_budget));
  checks.push('四方分析顺序由真实UI明确选择0→1→2→3，最大深度4、固定预算20000');
  for(let repetition=0;repetition<2;repetition++){
   const responsePromise=page.waitForResponse(response=>{if(!response.url().endsWith('/api/command'))return false;try{return response.request().postDataJSON()?.op==='analysis_start';}catch{return false;}});
   const clickAt=performance.now();await page.locator('#analysis-start').click();const response=await responsePromise;assert.ok(response.ok(),await response.text());const started=unwrap(await response.json());
   let actual;const deadline=performance.now()+30000;
   while(performance.now()<deadline){const current=unwrap(await api('api/analysis'));if(current?.id===started.id&&current.status!=='running'){actual=current;break;}await delay(25);}
   assert.ok(actual,'真实100子任务应在30秒内停止');
   await page.waitForFunction(({nodes,status})=>document.getElementById('analysis-nodes').textContent===String(nodes)&&document.getElementById('analysis-status').dataset.status===status,{nodes:actual.stats.search_nodes,status:actual.status});
   const wall=performance.now()-clickAt;
   assert.equal(actual.status,'budget_exhausted');assert.equal(actual.stats.search_nodes,20000);assert.equal(actual.completed_depth,3);assert.equal(actual.working_depth,4);assert.equal(actual.blocked.length,0);assert.equal(actual.coverage.root_blocked,0);
   assert.ok(actual.stats.domain_transitions>0&&actual.stats.feature_movegen_calls>0);assert.ok(actual.first_complete_ms>0&&actual.elapsed_ms>0);assert.ok(actual.candidates.length>0&&actual.candidates.length<=3);
   const measured={repetition:repetition+1,click_to_visible_result_ms:wall,engine_elapsed_ms:actual.elapsed_ms,engine_first_complete_ms:actual.first_complete_ms,search_nodes:actual.stats.search_nodes,completed_depth:actual.completed_depth,working_depth:actual.working_depth,blocked:actual.blocked.length,targets:{first_complete_under_1s:actual.first_complete_ms<=1000,engine_20000_under_5s:actual.elapsed_ms<=5000,click_to_result_under_5s:wall<=5000},report:actual};
   runs.push(measured);await fs.writeFile(path.join(out,`100子软件内实际计算-第${repetition+1}次.json`),JSON.stringify(measured,null,2));
  }
  assert.deepEqual(semantic(runs[1].report),semantic(runs[0].report));checks.push('重复真实计算均访问20000节点、完成3步/尝试4步、无未决分支，候选排序/PV/分项/统计一致');
  checks.push('点击到页面结果wall时间、Rust elapsed及first_complete_ms均来自实际计时，目标是否通过逐次保留');
  await page.locator('#analysis-candidates [data-analysis-candidate="0"]').click();assert.equal(await page.locator('.analysis-source').count(),1);assert.equal(await page.locator('.analysis-target').count(),1);
  await page.screenshot({path:path.join(out,'05-100子20000节点-Edge.png'),fullPage:false});checks.push('真实Edge截图同时展示100子棋盘、预算耗尽、完成3步/尝试4步、20000实际节点与推荐路径');
  assert.deepEqual(pageErrors,[]);assert.deepEqual(consoleErrors,[]);assert.deepEqual(external,[]);
  const report={browser:'Microsoft Edge',version:browser.version(),channel:'msedge',control:'Playwright JavaScript API / installed Microsoft Edge',headless:true,static_preview:false,executable:exe,viewport:[1920,1080],fixture:{id:fixture.id,path:fixturePath,sha256:crypto.createHash('sha256').update(fixtureBytes).digest('hex'),pieces:fixture.initial_pieces.length,source:fixture.source},api_assisted_setup:true,analysis_started_by_actual_ui:true,checks,runs,page_errors:pageErrors,console_errors:consoleErrors,external_requests:external,all_measured_targets_passed:runs.every(run=>Object.values(run.targets).every(Boolean)),functional_checks_passed:true,user_acceptance:'pending_after_delivery',preserved_other_results:'原15组验收、随机100子未决阻塞和CLI基准均单独保留，未由本局面替代'};
  await fs.writeFile(path.join(out,'EDGE_02_PERFORMANCE.json'),JSON.stringify(report,null,2));console.log(JSON.stringify({browser:report.browser,version:report.version,checks,runs:runs.map(({report,...metrics})=>metrics),all_measured_targets_passed:report.all_measured_targets_passed,page_errors:pageErrors,console_errors:consoleErrors,external_requests:external},null,2));
 }catch(error){if(page)try{await page.screenshot({path:path.join(out,'PERFORMANCE_FAILURE-实际Edge.png'),fullPage:false});}catch{}await fs.writeFile(path.join(out,'EDGE_02_PERFORMANCE_FAILURE.json'),JSON.stringify({functional_checks_passed:false,error:error.stack,runs,page_errors:pageErrors,console_errors:consoleErrors,external_requests:external},null,2));throw error;}
 finally{if(browser)await browser.close();if(proc)proc.kill();}
}
main().catch(error=>{console.error(error);process.exitCode=1;});
