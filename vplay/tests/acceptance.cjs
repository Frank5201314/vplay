// Real Microsoft Edge acceptance. Requires a built executable and Playwright installation.
const fs=require('node:fs/promises'),path=require('node:path'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {chromium}=require(process.env.VPLAY_PLAYWRIGHT||'playwright');
const root=path.resolve(__dirname,'../..'),out=process.env.VPLAY_OUTPUT||path.join(root,'outputs/99_临时测试/vplay-0.1.1');
const exe=process.env.VPLAY_EXE||path.join(root,'target/debug/junqi-play.exe');
const boardPath=process.env.VPLAY_BOARD||path.join(root,'data/board.json');
async function main(){
  await fs.mkdir(out,{recursive:true});const checks=[],errors=[],external=[];let browser;
  const childEnv={...process.env};
  if(process.env.VPLAY_CLEAN_RUNTIME==='1'){
    childEnv.PATH=path.join(process.env.SystemRoot||'C:/Windows','System32');
    for(const k of ['CARGO_HOME','RUSTUP_HOME','PYTHONPATH','NODE_PATH'])delete childEnv[k];
  }
  const proc=spawn(exe,['--board',boardPath,'--no-open'],{cwd:root,windowsHide:true,env:childEnv});
  const url=await new Promise((resolve,reject)=>{let log='';const timer=setTimeout(()=>reject(Error('Rust本机服务启动超时')),20000);proc.stdout.on('data',b=>{log+=b.toString();const m=log.match(/LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/);if(m){clearTimeout(timer);resolve(m[1]);}});proc.on('error',reject);proc.on('exit',code=>{clearTimeout(timer);reject(Error('Rust提前退出 '+code+' '+log));});});
  try{
    const html=await (await fetch(url)).text();const token=html.match(/name="vplay-token" content="([a-f0-9]+)"/)[1];
    assert.equal((await fetch(url+'api/state')).status,403);checks.push('API拒绝无本机会话令牌请求');
    assert.equal((await fetch(url+'api/state',{headers:{'X-VPlay-Token':token,Origin:'https://example.invalid'}})).status,403);checks.push('拒绝外部Origin');
    browser=await chromium.launch({channel:'msedge',headless:true});
    const context=await browser.newContext({viewport:{width:1440,height:1060},acceptDownloads:true});const page=await context.newPage();
    page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>{if(!r.url().startsWith(url)&&!r.url().startsWith('blob:'))external.push(r.url());});page.on('dialog',d=>d.accept());
    await page.goto(url);await page.locator('[data-node-id]').first().waitFor();assert.equal(await page.locator('[data-node-id]').count(),145);
    const board=JSON.parse(await fs.readFile(boardPath,'utf8'));const id=(x,y)=>board.nodes.find(n=>n.x===x&&n.y===y).id;
    const node=(x,y)=>page.locator(`[data-node-id="${id(x,y)}"]`);
    const placed=async(seat,piece,x,y)=>{await page.locator(`[data-seat="${seat}"]`).click();await page.locator(`[data-piece="${piece}"]`).click();await node(x,y).click();await page.getByRole('status').filter({hasText:`已在 (${x},${y}) 放置座位${seat} ${piece}`}).waitFor();};
    for(const a of [[0,'军长',6,4],[1,'连长',6,5],[1,'师长',6,6],[2,'炸弹',10,5],[3,'排长',11,6]])await placed(...a);
    assert.equal(await page.locator('.piece').count(),5);checks.push('鼠标手工摆出四家5枚棋子');
    await page.screenshot({path:path.join(out,'01-初始棋盘-Edge.png'),fullPage:true});
    await page.locator('[data-seat="0"]').click();await page.locator('[data-piece="军长"]').click();await node(4,6).click();await page.getByRole('status').filter({hasText:'库存'}).waitFor();assert.equal(await page.locator('.piece').count(),5);checks.push('Rust拒绝超额库存且编辑区不变');
    await page.locator('#start').click();await page.getByRole('status').filter({hasText:'勾选'}).waitFor();await page.locator('#accept').check();await page.locator('#start').click();await page.getByRole('status').filter({hasText:'已开始'}).waitFor();
    await node(6,4).click();await page.getByRole('status').filter({hasText:'合法目的地'}).waitFor();assert.ok((await node(6,5).getAttribute('class')).includes('legal'));
    await page.screenshot({path:path.join(out,'02-合法走法-Edge.png'),fullPage:true});checks.push('Rust合法目的地可视化');
    await node(15,7).click();await page.getByRole('status').filter({hasText:'非法走法'}).waitFor();assert.equal(await page.locator('#step').innerText(),'0 / 0');checks.push('非法移动被Rust阻止且历史不变');
    await node(6,5).click();await page.locator('#step').filter({hasText:'1 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),4);assert.match(await node(6,5).getAttribute('aria-label'),/军长/);
    await page.locator('#undo').click();await page.locator('#step').filter({hasText:'0 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),5);
    await page.locator('#redo').click();await page.locator('#step').filter({hasText:'1 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),4);checks.push('吃子、撤销恢复双方、重做正确');
    await node(6,5).click();await node(6,6).click();await page.locator('#step').filter({hasText:'2 / 2'}).waitFor();assert.equal(await page.locator('.piece').count(),3);checks.push('连续合法吃子');
    await page.screenshot({path:path.join(out,'03-走棋过程-Edge.png'),fullPage:true});
    const downloadPromise=page.waitForEvent('download');await page.locator('#save').click();const download=await downloadPromise;const savePath=path.join(out,'验收棋局.json');await download.saveAs(savePath);
    const save=JSON.parse(await fs.readFile(savePath,'utf8'));assert.equal(save.actions.length,2);assert.equal(save.cursor,2);checks.push('浏览器实际下载JSON存档');
    await page.locator('#reset').click();await page.locator('#step').filter({hasText:'0 / 0'}).waitFor();assert.equal(await page.locator('.piece').count(),5);checks.push('重新开局恢复初始且清空历史');
    await page.locator('#load').setInputFiles(savePath);await page.getByRole('status').filter({hasText:'完整重放并加载'}).waitFor();assert.equal(await page.locator('#step').innerText(),'2 / 2');assert.equal(await page.locator('.piece').count(),3);checks.push('实际文件加载、Rust完整重放一致');
    await page.locator('#first').click();await page.locator('#step').filter({hasText:'0 / 2'}).waitFor();await page.locator('#next').click();await page.locator('#step').filter({hasText:'1 / 2'}).waitFor();assert.equal(await page.locator('.piece').count(),4);
    await page.screenshot({path:path.join(out,'04-逐步复盘-Edge.png'),fullPage:true});checks.push('逐步复盘与起终点标记');
    const bad={...save,cursor:1,actions:[{seat:0,from:id(6,4),to:65535}]};await fs.writeFile(path.join(out,'损坏存档测试.json'),JSON.stringify(bad));await page.locator('#load').setInputFiles(path.join(out,'损坏存档测试.json'));await page.getByRole('status').filter({hasText:'重放失败'}).waitFor();assert.equal(await page.locator('#step').innerText(),'1 / 2');assert.equal(await page.locator('.piece').count(),4);checks.push('损坏历史加载拒绝、原会话保留');
    await page.reload();await page.locator('#step').filter({hasText:'1 / 2'}).waitFor();checks.push('刷新页面保留本机运行会话');
    await page.setViewportSize({width:390,height:900});assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));await page.screenshot({path:path.join(out,'05-窄屏-Edge.png'),fullPage:true});checks.push('390px窄屏无横向溢出');
    await page.setViewportSize({width:1440,height:1060});await page.locator('#edit').click();await page.locator('#clear').click();
    await placed(0,'炸弹',6,4);await placed(1,'司令',6,5);await page.locator('[data-seat="0"]').click();await page.locator('#start').click();
    await node(6,4).click();await node(6,5).click();await page.getByRole('status').filter({hasText:'司令阵亡后是否亮旗'}).waitFor();assert.equal(await page.locator('.piece').count(),2);assert.equal(await page.locator('#step').innerText(),'0 / 0');checks.push('未裁定司令效果停止整个战斗，双方与历史不变');
    await page.locator('#edit').click();await page.locator('#clear').click();await placed(0,'军长',6,4);await placed(1,'军旗',6,5);await placed(1,'地雷',4,10);await page.locator('[data-seat="0"]').click();await page.locator('#start').click();
    await node(6,4).click();await page.getByRole('status').filter({hasText:'吃军旗是否须先清雷'}).waitFor();assert.equal(await page.locator('.piece').count(),3);assert.equal(await page.locator('#step').innerText(),'0 / 0');checks.push('未裁定吃旗前提拒绝操作且原局面不变');
    await page.locator('#edit').click();if(!await page.locator('#rules').evaluate(el=>el.open))await page.locator('#rules summary').click();
    await page.locator('#flag').selectOption('false');await page.locator('#defeated').selectOption('false');await page.locator('#accept').check();await page.locator('#start').click();
    await node(6,4).click();await node(6,5).click();await page.locator('#step').filter({hasText:'1 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),1);
    await page.locator('#undo').click();await page.locator('#step').filter({hasText:'0 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),3);await page.locator('#redo').click();await page.locator('#step').filter({hasText:'1 / 1'}).waitFor();assert.equal(await page.locator('.piece').count(),1);checks.push('明确选择实验吃旗与清场后，派生效果可整步撤销重做');
    assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
    const report={browser:'Microsoft Edge',version:browser.version(),channel:'msedge',control:'Playwright JavaScript API; actual installed Microsoft Edge',headless:true,static_preview:false,executable:exe,child_without_developer_path:process.env.VPLAY_CLEAN_RUNTIME==='1',checks,js_errors:errors,external_requests:external,passed:true};
    await fs.writeFile(path.join(out,'EDGE_ACCEPTANCE.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report,null,2));
  }finally{if(browser)await browser.close();proc.kill();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
