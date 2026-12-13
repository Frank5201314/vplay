// V-Play 0.1.1 real Edge workflow. The 0.1 acceptance script is retained separately.
const fs=require('node:fs/promises'),path=require('node:path'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {chromium}=require(process.env.VPLAY_PLAYWRIGHT||'playwright');
const root=path.resolve(__dirname,'../..'),out=process.env.VPLAY_OUTPUT||path.join(root,'outputs/99_临时测试/vplay-0.1.1');
const exe=process.env.VPLAY_EXE||path.join(root,'target/debug/junqi-play.exe');
const boardPath=process.env.VPLAY_BOARD||path.join(root,'data/board.json');
const fixture=process.env.VPLAY_FIXTURE||path.join(out,'测试用100子示例.json');
async function main(){
 await fs.mkdir(out,{recursive:true});const checks=[],errors=[],external=[];let proc,browser,url,page;
 async function start(){proc=spawn(exe,['--board',boardPath,'--no-open'],{windowsHide:true,env:{...process.env,PATH:path.join(process.env.SystemRoot||'C:/Windows','System32'),CARGO_HOME:'',RUSTUP_HOME:'',NODE_PATH:'',PYTHONPATH:''}});return await new Promise((resolve,reject)=>{let text='';const t=setTimeout(()=>reject(Error('Rust启动超时')),15000);proc.stdout.on('data',b=>{text+=b.toString();const m=text.match(/LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/);if(m){clearTimeout(t);resolve(m[1]);}});proc.on('error',reject);proc.on('exit',c=>{clearTimeout(t);reject(Error('Rust退出 '+c+' '+text));});});}
 try{
  url=await start();browser=await chromium.launch({channel:'msedge',headless:true});const context=await browser.newContext({viewport:{width:1920,height:1080},acceptDownloads:true});page=await context.newPage();
  page.on('dialog',d=>d.accept());page.on('pageerror',e=>errors.push(e.message));page.on('console',m=>{if(/Content Security Policy/.test(m.text()))errors.push(m.text());});page.on('request',r=>{if(!r.url().startsWith(url)&&!r.url().startsWith('blob:'))external.push(r.url());});
  await page.goto(url);await page.locator('[data-node-id]').first().waitFor();assert.equal(await page.locator('[data-node-id]').count(),129);assert.equal(await page.locator('[data-region="center"]').count(),9);assert.equal(await page.locator('.arc-edge').count(),4);assert.equal(await page.locator('circle.camp-node').count(),20);
  const token=await page.locator('meta[name="vplay-token"]').getAttribute('content');const initial=await(await fetch(url+'api/state',{headers:{'X-VPlay-Token':token}})).json();
  await fs.writeFile(path.join(out,'LIVE_PROFILE.json'),JSON.stringify({layout:initial.layout,drawing:initial.drawing,source_board:initial.board}));
  const board=JSON.parse(await fs.readFile(boardPath,'utf8')),id=(x,y)=>board.nodes.find(n=>n.x===x&&n.y===y).id;
  const normalize=([a,b])=>a<b?`${a}:${b}`:`${b}:${a}`;
  const expectedRails=initial.drawing.rails.flatMap(e=>e.source_edges.map(normalize)).sort();
  const actualRails=(await page.locator('[data-rail-edge]').evaluateAll(es=>es.flatMap(e=>e.dataset.sourceEdges.split(' ')))).sort();assert.deepEqual(actualRails,expectedRails);assert.equal(new Set(actualRails).size,actualRails.length);
  const rear=initial.layout.rear_rail_correction;
  assert.equal(rear.road_only_edges.length,8);assert.equal(rear.promoted_road_edges.length,16);
  for(const e of rear.road_only_edges){const key=normalize(e);assert.ok(!actualRails.includes(key));assert.equal(await page.locator(`[data-road-edge="${key}"] .road-edge`).count(),1);}
  for(const e of rear.promoted_road_edges){const key=normalize(e);assert.ok(actualRails.includes(key));assert.equal(await page.locator(`[data-road-edge="${key}"]`).count(),1);}
  for(const n of initial.layout.internal_nodes)assert.equal(await page.locator(`[data-node-id="${n.node_id}"]`).count(),0);
  checks.push('129唯一棋位、中央九宫、20圆形行营和4弧线；路径点无点击入口');checks.push('SVG逐条源铁路集合与Rust绘图运行图一致，无重复或缺边');
  checks.push('Q59全部24段逐条核对：8段仅公路、16段铁路且保留公路属性');
  await page.screenshot({path:path.join(out,'00-空棋盘-Edge.png'),fullPage:true});await page.locator('#board').screenshot({path:path.join(out,'空棋盘主体-Edge.png')});
  await page.locator('#load').setInputFiles(fixture);await page.getByRole('status').filter({hasText:'完整重放并加载'}).waitFor();assert.equal(await page.locator('.piece').count(),100);
  await page.screenshot({path:path.join(out,'01-完整棋盘-Edge.png'),fullPage:true});await page.locator('#board').screenshot({path:path.join(out,'棋盘主体-Edge.png')});checks.push('100子合法合成布阵实际加载，四家朝向与全部棋种可见');
  await page.locator('#edit').click();await page.locator('#clear').click();
  const node=(x,y)=>page.locator(`[data-node-id="${id(x,y)}"]`);
  async function place(seat,piece,x,y){await page.locator(`[data-seat="${seat}"]`).click();await page.locator(`[data-piece="${piece}"]`).click();await node(x,y).click();await page.getByRole('status').filter({hasText:`已在 (${x},${y}) 放置座位${seat} ${piece}`}).waitFor();}
  for(const p of [[0,'军长',6,4],[1,'连长',6,5],[1,'师长',6,6],[2,'炸弹',10,5],[3,'排长',11,6],[0,'工兵',1,6],[0,'连长',8,2]])await place(...p);
  assert.equal(await page.locator('.piece').count(),7);checks.push('鼠标摆出四家7子未摆满局面');
  await page.locator('#show-rules').click();for(const name of ['commander','flag','defeated'])await page.locator('#'+name).selectOption('null');
  await page.locator('#accept').uncheck();await page.locator('#start').click();await page.getByRole('status').filter({hasText:'勾选'}).waitFor();await page.locator('#accept').check();
  async function download(name){const waiter=page.waitForEvent('download');await page.locator('#save').click();const d=await waiter,p=path.join(out,name);await d.saveAs(p);return p;}
  const partial=await download('未摆满测试局面.json');assert.equal(JSON.parse(await fs.readFile(partial,'utf8')).initial_pieces.length,7);checks.push('实际保存未摆满局面，实验配置须显式采用');
  await page.locator('[data-seat="0"]').click();await page.locator('#start').click();await page.getByRole('status').filter({hasText:'已开始'}).waitFor();
  async function move(from,to,n){await node(...from).click();await page.getByRole('status').filter({hasText:'合法目的地'}).waitFor();assert.ok((await node(...to).getAttribute('class')).includes('legal'));await node(...to).click();await page.locator('#step').filter({hasText:`${n} / ${n}`}).waitFor();}
  await move([8,2],[8,3],1);checks.push('执行确定的公路移动 (8,2)→(8,3)');
  await move([1,6],[4,6],2);checks.push('执行跨三段铁路移动 (1,6)→(4,6)');
  await node(6,4).click();await page.getByRole('status').filter({hasText:'合法目的地'}).waitFor();assert.ok((await node(6,5).getAttribute('class')).includes('attack'));
  await page.screenshot({path:path.join(out,'02-合法走法与攻击-Edge.png'),fullPage:true});
  await node(15,7).click();await page.getByRole('status').filter({hasText:'非法走法'}).waitFor();assert.equal(await page.locator('#step').innerText(),'2 / 2');checks.push('非法移动整步拒绝');
  await node(6,5).click();await page.locator('#step').filter({hasText:'3 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),6);
  await page.locator('#undo').click();await page.locator('#step').filter({hasText:'2 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),7);
  await page.locator('#redo').click();await page.locator('#step').filter({hasText:'3 / 3'}).waitFor();assert.equal(await page.locator('.piece').count(),6);checks.push('确定战果吃子及撤销重做恢复双方');
  await move([6,5],[6,6],4);assert.equal(await page.locator('.piece').count(),5);await page.screenshot({path:path.join(out,'03-走棋与战斗-Edge.png'),fullPage:true});
  const savePath=await download('完整操作棋局.json'),saved=JSON.parse(await fs.readFile(savePath,'utf8'));assert.equal(saved.actions.length,4);assert.equal(saved.schema_version,2);checks.push('实际导出含4步完整历史的v2 JSON');
  proc.kill();url=await start();await page.goto(url);await page.locator('[data-node-id]').first().waitFor();assert.equal(await page.locator('.piece').count(),0);await page.locator('#load').setInputFiles(savePath);await page.getByRole('status').filter({hasText:'完整重放并加载'}).waitFor();assert.equal(await page.locator('#step').innerText(),'4 / 4');assert.equal(await page.locator('.piece').count(),5);checks.push('真正结束进程、重新启动、从文件恢复完整棋局');
  const again=JSON.parse(await fs.readFile(await download('重新加载后保存.json'),'utf8'));assert.deepEqual(again,saved);checks.push('JSON往返内容一致');
  await page.locator('#first').click();await page.locator('#step').filter({hasText:'0 / 4'}).waitFor();for(let i=1;i<=4;i++){await page.locator('#next').click();await page.locator('#step').filter({hasText:`${i} / 4`}).waitFor();}checks.push('逐步完整复盘公路、铁路、两次战斗');
  await page.locator('#prev').click();await page.locator('#prev').click();await page.locator('#step').filter({hasText:'2 / 4'}).waitFor();await page.screenshot({path:path.join(out,'04-逐步复盘-Edge.png'),fullPage:true});
  const bad={...saved,cursor:1,actions:[{seat:0,from:id(6,4),to:37}]};const badPath=path.join(out,'不兼容路径点存档.json');await fs.writeFile(badPath,JSON.stringify(bad));const badBefore=await fs.readFile(badPath,'utf8');await page.locator('#load').setInputFiles(badPath);await page.getByRole('status').filter({hasText:'重放失败'}).waitFor();assert.equal(await page.locator('#step').innerText(),'2 / 4');assert.equal(await fs.readFile(badPath,'utf8'),badBefore);checks.push('不可落子路径点存档拒绝且原文件/当前会话不变');
  const legacy={...saved,schema_version:1,initial_pieces:[{node:id(7,5),seat:0,piece:'工兵'},{node:id(6,5),seat:0,piece:'地雷'},{node:id(8,5),seat:0,piece:'地雷'}],actions:[{seat:0,from:id(7,5),to:id(8,6)}],cursor:1};delete legacy.play_profile;
  const legacyPath=path.join(out,'不兼容旧铁路存档.json');await fs.writeFile(legacyPath,JSON.stringify(legacy));await page.locator('#load').setInputFiles(legacyPath);await page.getByRole('status').filter({hasText:'重放失败'}).waitFor();assert.equal(await page.locator('#step').innerText(),'2 / 4');checks.push('依赖已停用铁路的v1旧档明确拒绝');
  const old={...saved,schema_version:1};delete old.play_profile;const oldPath=path.join(out,'兼容v1旧档.json');await fs.writeFile(oldPath,JSON.stringify(old));await page.locator('#load').setInputFiles(oldPath);await page.getByRole('status').filter({hasText:'完整重放并加载'}).waitFor();assert.equal(await page.locator('#step').innerText(),'4 / 4');checks.push('兼容v1旧档完整重放继续支持');
  await page.locator('#first').click();await page.locator('#step').filter({hasText:'0 / 4'}).waitFor();await page.locator('#zoom-in').click();await page.locator('#zoom-in').click();assert.equal(await page.locator('#board').getAttribute('data-zoom'),'150');await node(6,4).click();await page.getByRole('status').filter({hasText:'合法目的地'}).waitFor();assert.ok((await node(6,4).getAttribute('class')).includes('selected'));await page.locator('#zoom-fit').click();checks.push('150%缩放后实际鼠标选子准确，自适应可恢复');
  await page.setViewportSize({width:1280,height:800});const boxes=await page.locator('[data-node-id] .hit').evaluateAll(es=>es.map(e=>{const r=e.getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height};}));for(let i=0;i<boxes.length;i++)for(let j=0;j<i;j++){const a=boxes[i],b=boxes[j];assert.ok(!(a.x<b.x+b.w&&a.x+a.w>b.x&&a.y<b.y+b.h&&a.y+a.h>b.y),'棋位点击区重叠');}
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));await page.screenshot({path:path.join(out,'05-较小窗口-Edge.png'),fullPage:true});checks.push('1280×800实际显示无全局横向溢出、129点击区不重叠');
  await page.setViewportSize({width:1920,height:1080});await page.locator('#edit').click();await page.locator('#clear').click();
  await place(0,'军长',6,1);await place(1,'连长',10,1);await page.locator('[data-seat="0"]').click();await page.locator('#start').click();await move([6,1],[10,1],1);assert.equal(await page.locator('.piece').count(),1);checks.push('普通子沿后方闭合铁路跨四段攻击，战果正确');
  await page.locator('#edit').click();await page.locator('#clear').click();await place(0,'军长',7,1);await page.locator('#start').click();await node(7,1).click();await node(6,3).click();await page.getByRole('status').filter({hasText:'非法走法'}).waitFor();assert.equal(await page.locator('#step').innerText(),'0 / 0');checks.push('实际点击拦截普通棋子后方直角转弯');
  await page.locator('#edit').click();await page.locator('#clear').click();await place(0,'工兵',7,1);await page.locator('#start').click();await move([7,1],[6,3],1);checks.push('实际点击工兵后方铁路转弯成功');
  await page.locator('#edit').click();await page.locator('#clear').click();await place(0,'工兵',7,1);await place(0,'地雷',6,1);await place(0,'地雷',10,1);await page.locator('#start').click();await node(7,1).click();await node(6,3).click();await page.getByRole('status').filter({hasText:'非法走法'}).waitFor();assert.equal(await page.locator('#step').innerText(),'0 / 0');checks.push('实际点击验证工兵不能穿越已堵住的铁路出口');
  assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
  const status=JSON.parse(await fs.readFile(path.join(root,'data/vplay-release-status.json'),'utf8'));
  const report={browser:'Microsoft Edge',version:browser.version(),channel:'msedge',control:'Playwright JavaScript API / installed Edge',headless:true,static_preview:false,viewport:[1920,1080],process_restart_verified:true,developer_path_removed:true,checks,errors,external_requests:external,functional_checks_passed:true,board_review_status:status.board_review_status,user_acceptance:'pending_after_delivery'};
  await fs.writeFile(path.join(out,'EDGE_011_REPORT.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report,null,2));
 }finally{if(browser)await browser.close();if(proc)proc.kill();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
