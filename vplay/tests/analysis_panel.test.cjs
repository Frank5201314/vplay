'use strict';
const assert=require('node:assert/strict'),fs=require('node:fs');
const A=require('../web/analysis.js');

assert.deepEqual(A.readOrder(['0','1','2','3'],0),[0,1,2,3]);
assert.throws(()=>A.readOrder(['','1','2','3'],0),/明确选择/);
assert.throws(()=>A.readOrder(['0','1','1','3'],0),/不重复/);
assert.throws(()=>A.readOrder(['1','0','2','3'],0),/当前行动方/);
assert.throws(()=>A.readOrder(['0','1','2','4'],0),/0至3/);
assert.deepEqual(A.orderFromSeat(['2','1','0','3'],0),[0,3,2,1]);
assert.throws(()=>A.orderFromSeat(['2','1','','3'],0),/明确选择/);
assert.throws(()=>A.orderFromSeat(['0','1','2','3'],null),/超出座位范围/);
assert.deepEqual(A.automaticOrder(['3','2','1','0'],{kind:'live',seat:2,turnOrder:[0,1,2,3]}),{order:[2,1,0,3],source:'local'});
assert.deepEqual(A.automaticOrder(['','','',''],{kind:'live',seat:2,turnOrder:[0,1,2,3]}),{order:[2,3,0,1],source:'feed'});
assert.throws(()=>A.automaticOrder(['','','',''],{kind:'live',seat:2,turnOrder:[0,2,0,3]}),/明确选择/);
assert.throws(()=>A.automaticOrder(['','','',''],{kind:'replay',seat:0}),/明确选择/);
assert.equal(A.bestMoveLabel({completed_depth:10,coverage:{root_total:20,root_evaluated:19,root_blocked:1}}),'已评分着法中最佳');
assert.equal(A.bestMoveLabel({completed_depth:10,coverage:{root_total:20,root_evaluated:20,root_blocked:0}}),'最佳走法');

// Two hidden support vertices belong to the one existing Rust drawing chain.
const drawing={roads:[{from:2,to:3,source_edges:[[2,3]]}],rails:[
 {from:1,to:2,source_edges:[[1,37],[37,39],[39,2]]},
 {from:2,to:3,source_edges:[[2,3]]}
]};
const result=A.routeHighlightKeys({from:1,to:3,kind:'rail',path:[1,37,39,2,3]},drawing);
assert.deepEqual(result.rails,['1:2','2:3']);
assert.deepEqual(result.roads,[]);
assert.deepEqual(A.routeHighlightKeys({from:2,to:3,kind:'road',path:[2,3]},drawing),{rails:['2:3'],roads:['2:3']});
assert.throws(()=>A.routeHighlightKeys({from:1,to:3,kind:'rail',path:[1,3]},drawing),/路径/);
assert.throws(()=>A.routeHighlightKeys({from:1,to:3,kind:'rail',path:[2,3]},drawing),/路径/);
assert.throws(()=>A.routeHighlightKeys({from:1,to:3,kind:'rail'},drawing),/路径/);

const candidate={action:{seat:0,from:5,to:10,kind:'road',path:[5,10]},score:341,
 breakdown:{material:320,rail_mobility:12,cooperation:5,camps:4,total:341},immediate_gain:0,
 counter_capture:{searched_enemy_reply:false,loss:0},pv:[]};
const html=A.candidateHtml(candidate,0,id=>`节点${id}`);
assert.match(html,/启发式分/);assert.match(html,/341/);assert.match(html,/尚未搜索到敌方应手/);
assert.doesNotMatch(html,/无风险|胜率/);
assert.match(html,/data-analysis-candidate="0"/);
assert.doesNotMatch(html,/战术压制|中央控制/);
const pressuring={...candidate,score:355,breakdown:{...candidate.breakdown,tactical_pressure:20,center_control:-6,total:355}};
const pressureHtml=A.candidateHtml(pressuring,0,String);
assert.match(pressureHtml,/<dt>战术压制<\/dt><dd>\+20<\/dd>/);
assert.match(pressureHtml,/<dt>中央控制<\/dt><dd>-6<\/dd>/);
assert.match(pressureHtml,/<dt>叶节点合计<\/dt><dd>\+355<\/dd>/);
const neutralHtml=A.candidateHtml(candidate,0,String,undefined,'open-center-pressure-v2');
assert.match(neutralHtml,/<dt>战术压制<\/dt><dd>0<\/dd>/);
assert.match(neutralHtml,/<dt>中央控制<\/dt><dd>0<\/dd>/);
assert.match(A.candidateHtml({...candidate,counter_capture:{searched_enemy_reply:true,loss:600}},0,String),/600/);
assert.ok(!A.candidateHtml({...candidate,action:{...candidate.action,from:'<script>'}},0,String).includes('<script>'));
assert.equal(A.formatElapsed(undefined),'—');assert.equal(A.formatElapsed(1275),'1.275 秒');
const trap={...candidate,action:{seat:0,from:5,to:7,kind:'rail',path:[5,6,7]},score:-470,immediate_gain:130,counter_capture:{searched_enemy_reply:true,loss:600},pv:[{action:{seat:0,from:5,to:7},losses:[{seat:1,piece:'排长',value:130}],material_delta:130}]};
assert.deepEqual(A.displayedCandidates({completed_depth:2,candidates:[candidate],root_scores:[candidate,trap]}),[candidate,trap]);
assert.match(A.candidateHtml(trap,1,String),/排长/);assert.match(A.candidateHtml(trap,1,String),/\+130/);assert.match(A.candidateHtml(trap,1,String),/600/);
assert.doesNotMatch(A.candidateHtml(trap,1,String),/data-analysis-preview/);
assert.match(A.candidateHtml(trap,1,String,undefined,undefined,true),/data-analysis-preview="1"/);
const seats=[{id:0,name:'东方'},{id:1,name:'北方'},{id:2,name:'西方'},{id:3,name:'南方'}];
const named=A.candidateHtml(trap,1,String,seats);
assert.match(named,/<small>东方 · 铁路/);
assert.match(named,/北方 排长/);
assert.deepEqual(A.displayedCandidates({completed_depth:0,candidates:[candidate],root_scores:[trap]}),[]);

const replayState={revision:5,cursor:0,history:[{seat:0,from:5,to:7}]};
const replay={state:replayState,seat:0,editing:false};
const report={revision:5,parameters:{root_seat:0},status:'completed',completed_depth:2,candidates:[candidate],root_scores:[candidate,trap]};
const compared=A.replayComparison(replay,report);
assert.equal(compared.status,'scored');assert.equal(compared.step,1);
assert.equal(compared.rank,2);assert.equal(compared.gap,811);assert.equal(compared.depth,2);
const tied={...trap,score:candidate.score};
assert.equal(A.replayComparison(replay,{...report,root_scores:[candidate,tied]}).tied,true);
assert.equal(A.replayComparison({...replay,seat:1},report).status,'other_seat');
assert.equal(A.replayComparison(replay,{...report,revision:4}).status,'ready');
assert.equal(A.replayComparison(replay,{...report,status:'stale'}).status,'ready');
assert.equal(A.replayComparison(replay,{...report,completed_depth:0,status:'blocked',blocked:[{action:trap.action,field:'equal_rank_both_die'}]}).status,'blocked');
assert.equal(A.replayComparison({...replay,state:{...replayState,cursor:1}},report),null);

const version=fs.readFileSync('crates/junqi-play/Cargo.toml','utf8').match(/^version = "([^"]+)"/m)[1];
const index=fs.readFileSync('vplay/web/index.html','utf8').replaceAll('__VERSION__',version);
const app=fs.readFileSync('vplay/web/app.js','utf8'),script=fs.readFileSync('vplay/web/analysis.js','utf8');
for(const id of ['analysis-panel','analysis-start','analysis-stop','analysis-order-0','analysis-order-1','analysis-order-2','analysis-order-3','analysis-depth','analysis-budget','analysis-candidates','analysis-stats','analysis-export','analysis-fixture-load','analysis-fixture-order','analysis-replay','analysis-replay-seat','analysis-replay-route','analysis-preview-dialog','analysis-preview-board','analysis-preview-slider'])assert.ok(index.includes(`id="${id}"`),`missing DOM #${id}`);
assert.match(index,/V-PLAY 0\.2/);assert.match(index,/启发式/);
assert.match(index,/<option value="10">10 层<\/option>/);
assert.match(index,/id="analysis-replay-auto-toggle"/);
assert.match(index,/id="analysis-deep-preset"/);
assert.match(index,/id="analysis-commander-policy"/);
assert.match(index,/id="analysis-best"/);
assert.match(app,/VPlayBridge/);assert.match(app,/vplay:render/);
assert.ok(script.includes('/api/analysis'));
assert.doesNotMatch(script,/op\s*:\s*['"]play['"]|\.search_nodes\s*\+\+|\.search_nodes\s*\+=/);
assert.ok(script.includes('data-source-edges'));
async function controllerChecks(){
 const saved={document:global.document,window:global.window,setTimeout:global.setTimeout,clearTimeout:global.clearTimeout};
 const elements=new Map(),selectors=new Map(),previewSelectors=new Map(),listeners=new Map(),calls=[];
 function element(){
  const classes=new Set();return {value:'',textContent:'',innerHTML:'',disabled:false,hidden:false,open:false,dataset:{},attributes:{},
   classList:{add(...xs){xs.forEach(x=>classes.add(x));},remove(...xs){xs.forEach(x=>classes.delete(x));},toggle(x,on){if(on)classes.add(x);else classes.delete(x);},contains:x=>classes.has(x)},
   showModal(){this.open=true;},close(){this.open=false;this.onclose?.();},
   querySelector:()=>null,querySelectorAll:()=>[],
   setAttribute(name,v){this.attributes[name]=v;},addEventListener(name,fn){this['on'+name]=fn;}};
 }
 const byId=id=>{if(!elements.has(id))elements.set(id,element());return elements.get(id);};
 const layout=JSON.parse(fs.readFileSync('data/board-layout.json','utf8'));
 const rootState={revision:1,seats,pieces:[{node:5,seat:0,piece:'师长'}],history:[],board:{nodes:[{id:5,x:6,y:1},{id:10,x:6,y:2}]},layout,drawing:{roads:[{from:5,to:10,source_edges:[[5,10]]}],rails:[]}};
 let snapshot={state:rootState,seat:0,editing:false,busy:false,draft:[],rules:{}},deferredStart=null,deferredPreview=null;
 const previewable={...candidate,pv:[{action:candidate.action,material_delta:130}]};
 const previewResponse={id:1,depth:1,frames:[
  {action:null,pieces:rootState.pieces,material_delta:0},
  {action:candidate.action,pieces:[{...rootState.pieces[0],node:10}],material_delta:130}
 ]};
 const actual={id:1,revision:1,parameters:{root_seat:0},status:'running',elapsed_ms:1275,completed_depth:1,working_depth:2,stats:{search_nodes:51,leaf_evaluations:23,generated_moves:52,cutoffs:3,blocked_branches:0,domain_transitions:50,feature_movegen_calls:9},candidates:[previewable],blocked:[],coverage:{root_total:3,root_evaluated:3,root_blocked:0}};
 try{
  global.document={getElementById:byId,querySelectorAll:()=>[],querySelector:()=>null};
  byId('board').querySelector=selector=>selectors.get(selector)||null;
  byId('board').querySelectorAll=()=>[...selectors.values()];
  byId('analysis-preview-board').querySelector=selector=>previewSelectors.get(selector)||null;
  global.window={addEventListener(name,fn){listeners.set(name,fn);}};
  let timers=0;
  const scheduled=new Map();
  global.setTimeout=(fn,delay)=>{scheduled.set(++timers,{fn,delay});return timers;};
  global.clearTimeout=id=>scheduled.delete(id);
  byId('analysis-depth').value='4';byId('analysis-budget').value='20000';
  const bridge={getSnapshot:()=>snapshot,ensureSession:async()=>rootState,request:async path=>path.endsWith('/fixtures')?{fixtures:[],deep_example:{id:'D10',name:'十层实例'}}:actual,
   seek:async cursor=>{snapshot={...snapshot,state:{...snapshot.state,cursor}};},
   command:async command=>{
    calls.push(command);
    if(command.op==='analysis_start'&&deferredStart)return deferredStart;
    if(command.op==='analysis_preview')return deferredPreview??previewResponse;
    if(command.rules_profile==='standard')return {analysis:{...actual,revision:snapshot.state.revision,status:'time_exhausted'}};
    return {analysis:command.op==='analysis_stop'?{...actual,status:'cancelled',stats:{...actual.stats,search_nodes:63}}:actual};
   }};
  byId('analysis-standard-rules').checked=false;
  A.mount(bridge);await Promise.resolve();
  assert.match(byId('analysis-order-0').innerHTML,/<option value="0">东方<\/option>/);
  assert.match(byId('analysis-fixture').innerHTML,/<option value="D10">D10 · 十层实例<\/option>/);
  await byId('analysis-start').onclick();assert.equal(calls.length,0);assert.match(byId('analysis-message').textContent,/明确选择/);
  for(let i=0;i<4;i++)byId(`analysis-order-${i}`).value=String(i);
  byId('analysis-depth').value='11';
  await byId('analysis-start').onclick();assert.equal(calls.length,0);assert.match(byId('analysis-message').textContent,/1 至 10 层/);
  byId('analysis-commander-policy').value='false';
  assert.equal(byId('analysis-commander-policy-field').hidden,true);
  byId('analysis-deep-preset').onclick();
  assert.equal(byId('analysis-depth').value,'10');
  assert.equal(byId('analysis-budget').value,'5000000');
  await byId('analysis-start').onclick();
  assert.deepEqual(calls[0],{op:'analysis_start',root_seat:0,order:[0,1,2,3],max_depth:10,node_budget:5000000});
  assert.match(byId('analysis-best').innerHTML,/最佳走法/);
  assert.equal(byId('analysis-nodes').textContent,'51');assert.equal(byId('analysis-elapsed').textContent,'1.275 秒');
  assert.equal(byId('analysis-depth-done').textContent,'1 层');assert.equal(byId('analysis-depth-working').textContent,'2 层');
  const rail=element(),source=element(),target=element();selectors.set('[data-road-edge="5:10"]',rail);selectors.set('[data-node-id="5"]',source);selectors.set('[data-node-id="10"]',target);
  const before=JSON.stringify(rootState);
  byId('analysis-candidates').onclick({target:{closest:selector=>selector==='[data-analysis-candidate]'?{dataset:{analysisCandidate:'0'}}:null}});
  assert.equal(rail.classList.contains('analysis-route'),true);assert.equal(source.classList.contains('analysis-source'),true);assert.equal(target.classList.contains('analysis-target'),true);
  assert.equal(JSON.stringify(rootState),before);assert.equal(calls.length,1,'candidate click sends no command');
  await byId('analysis-stop').onclick();assert.deepEqual(calls[1],{op:'analysis_stop',id:1});assert.equal(byId('analysis-nodes').textContent,'63');
  const previewRoot=byId('analysis-preview-board'),previewTarget=element();
  previewSelectors.set('[data-node-id="10"]',previewTarget);
  const clickPreview=()=>byId('analysis-candidates').onclick({target:{closest:selector=>selector==='[data-analysis-preview]'?{dataset:{analysisPreview:'0'}}:null}});
  await clickPreview();
  assert.deepEqual(calls[2],{op:'analysis_preview',id:1,depth:1,from:5,to:10});
  assert.equal(byId('analysis-preview-dialog').open,true);
  assert.match(byId('analysis-preview-summary').textContent,/分析深度 1 层/);
  assert.match(byId('analysis-preview-status').textContent,/0 \/ 1 · 起始局面/);
  assert.match(previewRoot.innerHTML,/节点5[^"]*师长/);
  byId('analysis-preview-next').onclick();
  assert.match(previewRoot.innerHTML,/节点10[^"]*师长/);
  assert.match(byId('analysis-preview-status').textContent,/本步团队子力 \+130 · 累计 \+130/);
  assert.equal(previewTarget.classList.contains('analysis-target'),true);
  assert.equal(rail.classList.contains('analysis-route'),true,'preview navigation must not touch the main route');
  assert.equal(JSON.stringify(rootState),before,'preview must not edit the current position');
  byId('analysis-preview-close').onclick();
  let resolvePreview;deferredPreview=new Promise(resolve=>{resolvePreview=resolve;});
  const pendingPreview=clickPreview();
  snapshot={...snapshot,seat:1};listeners.get('vplay:render')();assert.equal(byId('analysis-nodes').textContent,'—');assert.equal(rail.classList.contains('analysis-route'),false);
  resolvePreview(previewResponse);
  await pendingPreview;
  assert.equal(byId('analysis-preview-dialog').open,false);
  assert.equal(previewRoot.innerHTML,'');

  // A response arriving after an order/seat change is discarded and stopped.
  snapshot={...snapshot,seat:0};listeners.get('vplay:render')();
  let resolveStart;deferredStart=new Promise(resolve=>{resolveStart=resolve;});
  const pending=byId('analysis-start').onclick();
  for(let i=0;i<5;i++)await Promise.resolve();
  snapshot={...snapshot,seat:1};listeners.get('vplay:render')();
  resolveStart({analysis:{...actual,id:2,stats:{...actual.stats,search_nodes:999}}});
  await pending;
  assert.equal(byId('analysis-nodes').textContent,'—');assert.deepEqual(calls.at(-1),{op:'analysis_stop',id:2});

  byId('analysis-standard-rules').checked=true;
  byId('live-auto-analysis').checked=true;
  const timersBeforePause=timers;
  const live={game_id:'public-fixture',sequence:3,active_seat:0,following_latest:false};
  snapshot={...snapshot,seat:0,state:{...rootState,revision:2,live}};listeners.get('vplay:render')();
  assert.equal(timers,timersBeforePause,'paused replay must not schedule automatic analysis');
  snapshot={...snapshot,state:{...snapshot.state,revision:3,live:{...live,following_latest:true}}};listeners.get('vplay:render')();
  assert.equal(timers,timersBeforePause+1,'returning to latest can schedule automatic analysis');
  const onlineTask=scheduled.get(timers);
  scheduled.delete(timers);
  for(let i=0;i<4;i++)byId('analysis-order-'+i).value='';
  snapshot={...snapshot,state:{...snapshot.state,live:{...snapshot.state.live,turn_order:[0,3,2,1]}}};
  deferredStart=null;
  await onlineTask.fn();
  assert.deepEqual(calls.at(-1).order,[0,3,2,1]);
  assert.equal(calls.at(-1).rules_profile,undefined);
  const timersBeforeHeartbeat=timers;
  snapshot={...snapshot,state:{...snapshot.state,live:{...snapshot.state.live,sequence:4}}};
  listeners.get('vplay:render')();
  assert.equal(timers,timersBeforeHeartbeat,'sequence-only heartbeat leaves the analysis alone');

  byId('live-auto-analysis').checked=false;
  const replayAuto=byId('analysis-replay-auto-toggle');
  replayAuto.checked=true;
  byId('analysis-configured-contacts').checked=true;
  byId('analysis-configured-contacts').onchange();
  assert.equal(byId('analysis-commander-policy-field').hidden,false);
  for(let i=0;i<4;i++)byId('analysis-order-'+i).value=String(i);
  const replayMove={seat:0,from:5,to:10};
  snapshot={...snapshot,state:{...rootState,revision:4,cursor:0,history:[replayMove]}};
  listeners.get('vplay:render')();
  const replayTask=scheduled.get(timers);
  scheduled.delete(timers);
  await replayTask.fn();
  assert.deepEqual(calls.at(-1).order,[0,1,2,3]);
  assert.equal(calls.at(-1).root_seat,replayMove.seat);
  assert.equal(calls.at(-1).configured_contacts,true);
  assert.equal(calls.at(-1).commander_reveals,false);

  replayAuto.checked=false;
  byId('analysis-configured-contacts').checked=false;
  for(let i=0;i<4;i++)byId('analysis-order-'+i).value='';
  byId('analysis-depth').value='4';
  byId('analysis-budget').value='invalid legacy budget';
  snapshot={...snapshot,state:rootState,seat:0};
  listeners.get('vplay:render')();
  await byId('analysis-start').onclick();
  assert.deepEqual(calls.at(-1),{op:'analysis_start',root_seat:0,rules_profile:'standard',time_ms:5000,max_depth:4});
  assert.match(index,/<input id="analysis-standard-rules" type="checkbox" checked>/);
  assert.equal(byId('analysis-order-controls').hidden,true);
  assert.equal(byId('analysis-budget').disabled,true);
  assert.match(byId('analysis-status').textContent,/达到时间预算/);
  assert.match(byId('analysis-best').innerHTML,/data-analysis-preview/);

  snapshot={...snapshot,state:{...rootState,revision:5,cursor:1,history:[replayMove]}};
  listeners.get('vplay:render')();
  await byId('analysis-review-whole').onclick();
  assert.deepEqual(calls.at(-1),{op:'analysis_start',revision:5,root_seat:0,rules_profile:'standard',time_ms:5000,max_depth:4});
  assert.match(byId('analysis-message').textContent,/1 手里判定 1 手/);
  assert.equal(snapshot.state.cursor,1);
  assert.equal(calls.some(({op})=>op==='play'),false);
 }finally{for(const [key,v]of Object.entries(saved)){if(v===undefined)delete global[key];else global[key]=v;}}
}
controllerChecks().then(()=>console.log('Analysis panel contracts passed: explicit order, existing-edge witnesses, real metric display, cancellation, stale rejection, no automatic move')).catch(error=>{console.error(error);process.exitCode=1;});
