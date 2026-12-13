'use strict';
const $=id=>document.getElementById(id),E=PlayerBoard.esc;
const token=document.querySelector('meta[name=vplay-token]').content;
const maxFileBytes=4*1024*1024;
const ruleFields={equal:'equal_rank_both_die',arcs:'allow_multiple_arcs',commander:'commander_death_reveals_flag',flag:'flag_capture_requires_cleared_mines',defeated:'defeated_pieces_remain'};
let state,board,draft=[],catalog=[],editing=true,seat=0,tool='军长',selected=null,targets=[],busy=false;
let localBeforeLive=null;
let darkSetup=null;
let computerPaused=false,computerTimer=null;
let replayDocument=0;
const seatName=id=>PlayerBoard.seatName(state.seats,id);
const followsLatest=live=>!!live&&live.following_latest!==false;
function tell(text,error=false){$('message').textContent=text;$('message').classList.toggle('error',error);}
async function request(path,body,signal){
  const response=await fetch(path,{method:body?'POST':'GET',headers:{'X-VPlay-Token':token,...(body?{'Content-Type':'application/json'}:{})},...(body?{body:JSON.stringify(body)}:{}),signal});
  const raw=await response.text();let data;try{data=JSON.parse(raw);}catch{throw Error(raw);}
  if(!response.ok)throw Error(data.error||'本机请求失败');return data;
}
async function command(body){return request('/api/command',{revision:state.revision,...body});}
async function act(fn){if(busy)return;busy=true;try{await fn();}catch(e){const pending=/UnresolvedRule\(([^)]+)\)/.exec(e.message);const labels={flag_capture_requires_cleared_mines:'吃军旗是否须先清雷',commander_death_reveals_flag:'司令阵亡后是否亮旗',defeated_pieces_remain:'失旗后棋子保留还是清场',defeated_pieces_passable:'已败棋子能否穿越',defeated_pieces_capturable:'已败棋子能否被吃'};tell(pending?`未裁定规则：${labels[pending[1]]||pending[1]}。本次操作已停止，棋盘与历史不变；可返回编辑选择明确的本地实验配置。`:e.message,true);}finally{busy=false;render();}}
function coord(id){const n=board.nodes.find(n=>n.id===id);return n?`(${n.x},${n.y})`:`节点${id}`;}
function readRules(){
  const r=structuredClone(state.rules);
  r.equal_rank_both_die=JSON.parse($('equal').value);r.allow_multiple_arcs=JSON.parse($('arcs').value);
  r.commander_death_reveals_flag=JSON.parse($('commander').value);r.flag_capture_requires_cleared_mines=JSON.parse($('flag').value);
  r.defeated_pieces_remain=JSON.parse($('defeated').value);
  r.defeated_pieces_passable=r.defeated_pieces_remain===null?null:false;
  r.defeated_pieces_capturable=r.defeated_pieces_remain===null?null:false;
  return r;
}
function syncRules(){
  for(const [id,key] of Object.entries(ruleFields))$(id).value=JSON.stringify(state.rules[key]);
  $('accept').checked=state.has_session;
}
function computerLabel(game){
  if(state.cursor<state.history.length)return `复盘 · 第 ${state.cursor} 手`;
  if(game.finished){
    if(game.winner_team==null)return '对局结束 · 和棋';
    return state.rules.seat_teams[game.human_seat]===game.winner_team?'对局结束 · 本方获胜':'对局结束 · 对方获胜';
  }
  if(game.can_play)return `轮到你 · ${seatName(game.human_seat)}`;
  if(computerPaused)return '电脑已暂停';
  return game.active_seat==null?'等待下一手':`${seatName(game.active_seat)}电脑准备走棋`;
}
function canAdvanceComputer(){
  const game=state?.computer;
  return Boolean(game?.thinking&&!editing&&!busy&&!computerPaused&&!state.live&&!game.finished&&
    !document.querySelector('dialog[open]')&&
    state.cursor===state.history.length&&
    Number.isInteger(game.active_seat)&&game.active_seat!==game.human_seat);
}
function scheduleComputer(){
  if(computerTimer!==null){clearTimeout(computerTimer);computerTimer=null;}
  if(!canAdvanceComputer())return;
  const revision=state.revision;
  computerTimer=setTimeout(()=>{
    computerTimer=null;
    if(!canAdvanceComputer()||state.revision!==revision)return;
    return act(async()=>{
      const previousCursor=state.cursor;
      tell(`${seatName(state.computer.active_seat)}电脑正在思考…`);
      try{
        state=await command({op:'computer_step'});
      }catch(error){
        computerPaused=true;
        throw error;
      }
      selected=null;targets=[];
      const action=state.history[state.cursor-1];
      if(state.computer?.finished)tell(computerLabel(state.computer));
      else if(action&&state.cursor>previousCursor)tell(`${seatName(action.seat)}电脑走 ${coord(action.from)} → ${coord(action.to)}。`);
    });
  },85);
}
function enterComputerGame(next){
  state=next;editing=false;darkSetup=null;draft=[];
  seat=next.computer.human_seat;selected=null;targets=[];computerPaused=false;
  $('quick-seat').value=String(seat);
  $('quick-mode').value=next.dark?'dark':'open';
  syncRules();
  tell(computerLabel(next.computer));
}
function replaySeat(current){
  const recorded=current.history[current.cursor];
  if(recorded)return recorded.seat;
  const last=current.history[current.cursor-1];
  let actor=last?(last.seat+1)%4:(current.rules?.first_seat??0);
  for(let skipped=0;skipped<4&&current.defeated?.[actor];skipped++)actor=(actor+1)%4;
  return actor;
}
function showReplayLine(next,pauseComputer=false){
  state=next;editing=!state.has_session;darkSetup=null;draft=[];
  seat=state.dark?.perspective??state.computer?.human_seat??replaySeat(state);
  selected=null;targets=[];computerPaused=pauseComputer&&Boolean(state.computer?.thinking);
  syncRules();
}
const visibleVariationTree=()=>!editing&&!state?.live?state?.variation_tree:null;
function renderVariationTree(tree){
  const panel=$('variation-tree'),list=$('variation-list');
  panel.hidden=!tree;
  if(!tree){list.replaceChildren();return;}
  const {active_id:active,nodes}=tree;
  const branches=new Map(nodes.map(node=>[node.id,node]));
  const children=new Map();
  for(const node of nodes){
    if(!children.has(node.parent_id))children.set(node.parent_id,[]);
    children.get(node.parent_id).push(node);
  }
  const activePath=new Set();
  for(let node=branches.get(active);node;node=branches.get(node.parent_id))activePath.add(node.id);
  const rows=[];
  function appendRows(parent,depth){
    for(const node of children.get(parent)??[]){
      const isRoot=node.parent_id===null;
      const name=isRoot?'主线':`变例 ${node.id}`;
      const source=node.at==='opening'?'原布阵':`从第 ${node.source_cursor} 手分出`;
      const details=`${isRoot?'':source+' · '}${node.cursor} / ${node.length} 手`;
      const current=node.id===active?' aria-current="true"':'';
      const remove=activePath.has(node.id)?'':`<button type="button" data-variation-delete="${E(node.id)}" aria-label="删除${E(name)}"${busy?' disabled':''}>删除</button>`;
      rows.push(`<li data-variation-depth="${Math.min(4,depth)}"><button type="button" data-variation-switch="${E(node.id)}"${current}${busy?' disabled':''}><strong>${E(name)}</strong><small>${E(details)}</small></button>${remove}</li>`);
      appendRows(node.id,depth+1);
    }
  }
  appendRows(null,0);
  const focused=list.contains(document.activeElement)?document.activeElement?.dataset.variationSwitch:undefined;
  list.innerHTML=rows.join('');
  if(focused!==undefined)list.querySelector(`[data-variation-switch="${E(focused)}"]`)?.focus({preventScroll:true});
  $('variation-save-hint').hidden=tree.can_save;
}
function render(){
  if(!state)return;
  const following=state.live!=null;
  const dark=!editing&&state.dark;
  const computer=!editing&&state.computer;
  const jgs=!editing&&state.jgs;
  const latest=followsLatest(state.live);
  const replayLocked=editing||latest;
  const focusedNode=$('board').contains(document.activeElement)
    ? document.activeElement.closest('[data-node-id]')?.dataset.nodeId
    : undefined;
  const pieces=editing?draft:state.pieces;
  $('board-notice-title').textContent=computer?'本机练习':jgs?'本地棋谱':dark?'四暗实战':'实验性棋盘 / 测试模式';
  $('board-notice-text').textContent=computer?'自动轮转。其余三方由电脑走，可暂停、悔棋和复盘。':jgs?'按文件中的记录逐手复盘，可在明牌和四暗之间切换。'
    :dark?'分析采用本方身份、已记录的观察和手动标记。':
      '109 个非行营棋位（含中央九宫）加 20 个行营，共 129 个可落子点。行动方手动选择，遇到未裁定效果时暂停。';
  $('mode-title').textContent=following?'棋谱跟随':computer?'人机对弈':dark?'本方视角':jgs?'复盘与行动方':editing?'手工摆棋':'选择行动方';
  $('mode-badge').textContent=latest?'只读':following?'暂停':computer?(dark?'四暗':'明牌'):jgs?'本地棋谱':dark?'四暗':editing?'编辑':'手动测试';
  $('mode-hint').textContent=latest?'棋盘随公开棋谱更新。断开后可继续使用本机工作区。'
    :following?'在复盘区选择历史着法，再选择分析方。新着法会继续进入棋谱。'
    :computer?computerLabel(computer)
    :dark?(dark.recording?'四暗实战使用开局时选定的本方视角。':'选择自己的座位后回看或分析。')
    :jgs?'在复盘区选择历史手数；选择要用明牌分析的行动方。'
    :editing?'选一方和棋种，再点击棋盘放置。已有棋子会被替换。'
    :'点击当前方棋子，再点击绿色目的地。行动方由你手动选择。';
  const seats=state.seats??PlayerBoard.fallbackSeats;
  const quickSeat=$('quick-seat');
  if(!quickSeat.options.length){
    quickSeat.replaceChildren(...seats.map(({id})=>new Option(seatName(id),String(id))));
  }
  quickSeat.disabled=$('quick-mode').disabled=following||busy;
  $('quick-start').disabled=following||busy;
  $('quick-start').textContent=computer?'重新随机开局':'快速开局';
  const variationTree=visibleVariationTree();
  $('fork-tools').hidden=Boolean(editing||!state.has_session||following||dark?.recording&&!computer);
  $('fork-opening').disabled=$('fork-cursor').disabled=busy;
  $('branch-tools').hidden=Boolean(!state.branch||editing||following);
  $('restore-replay').disabled=busy;
  if(state.branch){
    const active=variationTree?.nodes.find(node=>node.id===variationTree.active_id);
    const nested=Number.isInteger(active?.parent_id)&&active.parent_id!==0;
    const parent=nested?`变例 ${active.parent_id}`:'原棋谱';
    $('branch-source').textContent=state.branch.at==='opening'?`以${parent}布阵开局`:`从${parent}第 ${state.branch.source_cursor} 手续局`;
    $('restore-replay').textContent=nested?'返回上级变例':'返回原棋谱';
  }
  $('seat-title').textContent=computer?'四方席位':dark?'本方座位':jgs?'明牌行动方':'选择方 / 当前行动方';
  $('seats').replaceChildren(...seats.map(({id,color})=>{
    const button=document.createElement('button');
    button.dataset.seat=id;
    button.disabled=Boolean((latest&&state.live.active_seat!=null)||dark?.recording||computer&&(dark||state.cursor===state.history.length));
    button.classList.toggle('active',computer&&state.cursor===state.history.length?computer.active_seat===id:seat===id);
    if(color)button.style.setProperty('--seat',color);
    else button.classList.add(`color-${id}`);
    button.textContent=seatName(id)+(computer?(id===computer.human_seat?' · 你':' · 电脑'):'')+(state.defeated?.[id]&&!editing?' · 已淘汰':'');
    return button;
  }));
  $('jgs-source').hidden=!jgs;
  $('dark-new').hidden=Boolean(computer||!(dark||jgs));
  if(jgs){
    $('jgs-name').textContent=jgs.name;
    $('jgs-progress').textContent=`已导入 ${jgs.decoded_moves} 手 · 文件 ${jgs.total_records} 条记录`;
    $('jgs-stop').hidden=!jgs.stop_reason;
    $('jgs-stop').textContent=jgs.stop_reason?`导入止于第 ${jgs.decoded_moves} 手。 ${jgs.stop_reason}`:'';
  }
  $('count').textContent=`${pieces.filter(p=>p.seat===seat).length} / 25`;
  $('opening-hint').textContent=`当前选择${seatName(seat)}。导入会替换该方布阵。导出需完整的合法开局布阵。`;
  const placingUnknown=Boolean(darkSetup&&seat!==darkSetup.perspective);
  $('opening-import').disabled=$('opening-export').disabled=!editing||!!darkSetup;
  $('palette').innerHTML=placingUnknown?'<button type="button" data-piece="unknown" class="active">暗子</button>':
    catalog.map(p=>{const count=pieces.filter(t=>t.seat===seat&&t.piece===p.piece).length;return `<button data-piece="${E(p.piece)}" class="${tool===p.piece?'active':''}">${E(p.piece)}<small>${count} / ${p.count}</small></button>`;}).join('');
  $('dark-setup-toggle').textContent=darkSetup?(darkSetup.original.editing?'返回明牌摆局':'取消新局'):'摆四暗实战局';
  $('dark-setup-side').hidden=!darkSetup;
  if(darkSetup){
    const perspective=$('dark-setup-perspective');
    perspective.replaceChildren(...seats.map(({id})=>new Option(seatName(id),String(id))));
    perspective.value=String(darkSetup.perspective);
    perspective.disabled=draft.length>0;
  }
  $('dark-setup-hint').hidden=!darkSetup;
  $('dark-setup-hint').textContent=darkSetup?`本方是${seatName(darkSetup.perspective)}。为本方指定棋种，为其他座位放置暗子。`:'';
  $('validate').hidden=$('demo').hidden=Boolean(darkSetup);
  $('erase').classList.toggle('active',tool===null);$('editor').hidden=!editing;
  $('editor-hint').hidden=!editing||!!darkSetup;
  $('start').hidden=!editing||!!darkSetup;$('dark-setup-start').hidden=!editing||!darkSetup;
  $('edit').hidden=editing||following||!!jgs||!!dark||!!computer;
  for(const id of [...Object.keys(ruleFields),'accept'])$(id).disabled=!editing;
  $('accept').closest('label').hidden=following||!!jgs||!!dark;
  $('load').disabled=following;
  $('load-label').setAttribute('aria-disabled',String(following));
  $('jgs-import').disabled=following;
  const canExportDark=dark&&computer?.finished&&state.cursor===state.history.length;
  $('save').disabled=Boolean(darkSetup||(variationTree?!variationTree.can_save:jgs||dark&&!canExportDark));
  $('save').textContent=following?'↓ 保存快照':variationTree?'↓ 保存变例树':canExportDark?'↓ 保存明牌棋谱':'↓ 保存棋局';
  $('analysis-fixture-load').disabled=following||!!jgs||!!dark;
  $('live-panel').hidden=Boolean(dark||jgs||darkSetup||computer);
  $('board').dataset.following=String(following);
  $('board').setAttribute('aria-disabled',String(following||Boolean(jgs&&!dark)));
  const visiblePieces=dark?window.VPlayDark?.annotate(pieces,dark)??pieces:pieces;
  $('board').innerHTML=PlayerBoard.boardSvg(state.layout,state.drawing,visiblePieces,selected,targets,!editing&&state.cursor?state.history[state.cursor-1]:null,state.seats);
  if(focusedNode!==undefined)$('board').querySelector(`[data-node-id="${focusedNode}"]`)?.focus({preventScroll:true});
  if(latest)$('board-status').textContent=state.live.active_seat==null?'棋谱跟随 · 行动方未提供':`棋谱跟随 · ${seatName(seat)}行动`;
  else if(following)$('board-status').textContent=`暂停看盘 · 第 ${state.cursor} 步 · ${seatName(seat)}分析`;
  else if(computer)$('board-status').textContent=`${dark?'四暗':'明牌'}对弈 · ${computerLabel(computer)}`;
  else if(dark)$('board-status').textContent=`四暗 · ${seatName(dark.perspective)}视角 · 第 ${state.cursor} 手`;
  else if(jgs)$('board-status').textContent=`JGS 明牌复盘 · 第 ${state.cursor} 手`;
  else $('board-status').textContent=editing?`编辑人工局面 · 已摆 ${pieces.length} 子`:`${seatName(seat)} 行动 · 手动测试模式`;
  $('step').textContent=`${state.cursor} / ${state.history.length}`;
  $('timeline').max=state.history.length;$('timeline').value=state.cursor;$('timeline').disabled=replayLocked;
  $('computer-controls').hidden=!computer;
  $('undo').textContent=computer?'↶ 悔一回合':'↶ 撤销';
  if(computer){
    $('computer-status').textContent=computerLabel(computer);
    $('computer-pause').textContent=computerPaused?'继续电脑走棋':'暂停电脑走棋';
    $('computer-pause').disabled=computer.finished||state.cursor<state.history.length;
  }
  $('undo').disabled=busy||replayLocked||(computer?!computer.can_undo:state.cursor===0);
  for(const id of ['prev','first'])$(id).disabled=replayLocked||state.cursor===0;
  for(const id of ['redo','next','last'])$(id).disabled=replayLocked||state.cursor===state.history.length;
  $('reset').disabled=editing||following||!!jgs||!!dark||!!computer||!state.has_session;
  $('history-hint').textContent=latest?'选择「暂停看盘」即可回看历史。':computer?'悔一回合回到你上次落子之前，也可逐手回看。':following?'可用 ← 和 → 逐步复盘，按 Home 或 End 跳至首尾。选择「回到最新」恢复跟随。':jgs?'用 ← 和 → 逐手复盘，或按 Home、End 跳至首尾。':dark?'可以回看历史，录入新手请先跳至最新一步。':editing?'保存编辑局面或开始操作，会以所摆棋子作为初始状态。':state.cursor<state.history.length?'正在复盘。走新棋前会确认是否替换后续历史。':'位于最新一步。可用 ← 和 → 逐步复盘，按 Home 或 End 跳至首尾。';
  renderVariationTree(variationTree);
  const outcome={attacker_wins:'攻方胜',defender_wins:'守方胜',both_die:'双方同尽'};
  const attacker=(move,effect)=>dark&&move.seat!==dark.perspective?'暗子':effect?.attacker??'';
  $('history').innerHTML=state.history.map((a,i)=>{
    const effect=state.effects[i];
    const result=effect?(outcome[effect.battle]||'移动'):'待回看';
    return `<li><button data-cursor="${i+1}" class="${i+1===state.cursor?'current':''} ${i>=state.cursor?'future':''}"${i+1===state.cursor?' aria-current="step"':''}${latest?' disabled':''}>${i+1}. ${E(seatName(a.seat))} ${E(attacker(a,effect))}<br>${coord(a.from)} → ${coord(a.to)} · ${result}</button></li>`;
  }).join('');
  const e=state.cursor?state.effects[state.cursor-1]:null;
  const defender=e?.battle?(dark?(e.defender_seat===dark.perspective?e.defender??'本方棋子':'暗子'):e.defender):null;
  $('effect').textContent=editing?'编辑摆局只检查节点、占位与库存。完整初始布阵另行检查。':e?`第 ${state.cursor} 步：${attacker(state.history[state.cursor-1],e)}${defender?' 对 '+defender:''} · ${outcome[e.battle]||'普通移动'}。${e.revealed_flags?.some(Boolean)?' 已记录亮旗。':''}`:following||jgs||dark?'棋谱初始局面。':'初始局面。点选棋子，合法目的地由 Rust 返回。';
  const teams=[0,1].map(team=>seats
    .filter(({id})=>state.rules.seat_teams[id]===team)
    .map(({id})=>seatName(id)).join('和'));
  $('allies').textContent=teams.join('、');
  $('rules-json').textContent=JSON.stringify(editing?readRules():state.rules,null,2);
  window.dispatchEvent(new CustomEvent('vplay:render'));
  scheduleComputer();
}
async function startSession(operate=true){
  if(state.live)throw Error('请先断开棋谱跟随。');
  if(darkSetup)throw Error('请使用「开始四暗记录」保存这次暗局。');
  if(!$('accept').checked){$('rules').open=true;throw Error('请阅读实验配置并勾选采用；未裁定项仍可保持未决。');}
  state=await command({op:'new',pieces:draft,rules:readRules(),accepted:true});
  replayDocument++;
  if(operate){editing=false;$('rules').open=false;}selected=null;targets=[];syncRules();
}
function selectSeat(id){
  if(!state||busy||(!editing&&state.dark)||(state.computer&&state.cursor===state.history.length)||(followsLatest(state.live)&&state.live.active_seat!=null)||!(state.seats??PlayerBoard.fallbackSeats).some(s=>s.id===id))return false;
  seat=id;
  selected=null;
  targets=[];
  render();
  tell(state.live||(!editing&&state.jgs)?`选择${seatName(seat)}为分析方。`:`当前选择${seatName(seat)}。`);
  return true;
}
async function clickNode(node){
  if(!state||busy||state.live)return;
  const computer=!editing&&state.computer;
  if(computer){
    const player=computer.human_seat;
    const piece=state.pieces.find(item=>item.node===node);
    if(state.dark&&piece&&piece.seat!==player&&selected===null){
      window.VPlayDark?.selectNode(node);return;
    }
    if(!computer.can_play){
      tell(computerLabel(computer));
      return;
    }
    await act(async()=>{
      if(piece?.seat===player){
        if(selected===node){selected=null;targets=[];tell('已取消选择。');return;}
        const result=await command({op:'legal',seat:player});
        selected=node;targets=[...new Set(result.moves.filter(move=>move.from===node).map(move=>move.to))];
        tell(`已选择 ${piece.piece} ${coord(node)}，可走 ${targets.length} 处。`);
        return;
      }
      if(selected===null||!targets.includes(node))throw Error('请选择本方棋子和它的合法目的地。');
      const replacing=state.history.length-state.cursor;
      if(replacing>0&&!confirm('从历史局面换一种走法？本次将替换后续 '+replacing+' 手。'))return;
      state=await command({op:'computer_play',from:selected,to:node});
      selected=null;targets=[];seat=player;
      tell(computerLabel(state.computer));
    });
    return;
  }
  if(!editing&&state.dark){window.VPlayDark?.selectNode(node);return;}
  if(!editing&&state.jgs)return;
  await act(async()=>{
    if(editing){
      if(darkSetup){
        const pieces=draft.filter(piece=>piece.node!==node);
        if(tool!==null){
          const piece=seat===darkSetup.perspective?tool:null;
          const placed=pieces.filter(item=>item.seat===seat);
          if(placed.length>=25)throw Error('每方最多摆 25 子。');
          if(piece&&placed.filter(item=>item.piece===piece).length>=catalog.find(item=>item.piece===piece).count){
            throw Error(`${piece}已达到本方数量上限。`);
          }
          pieces.push({node,seat,piece});
        }
        draft=pieces;
        tell(tool===null?`已移除 ${coord(node)} 的棋子。`:`已放置${seatName(seat)} ${seat===darkSetup.perspective?tool:'暗子'}。`);
        return;
      }
      const pieces=draft.filter(p=>p.node!==node);if(tool!==null)pieces.push({node,seat,piece:tool});
      const checked=await command({op:'check_position',pieces});draft=checked.pieces;
      tell(tool===null?`已移除 ${coord(node)} 的棋子。`:`已在 ${coord(node)} 放置${seatName(seat)} ${tool}。`);return;
    }
    const piece=state.pieces.find(p=>p.node===node);
    if(piece&&piece.seat===seat){
      if(selected===node){selected=null;targets=[];tell('已取消选择。');return;}
      const result=await command({op:'legal',seat});selected=node;targets=[...new Set(result.moves.filter(m=>m.from===node).map(m=>m.to))];
      tell(`已选择 ${piece.piece} ${coord(node)}：${targets.length} 个合法目的地。`);return;
    }
    if(selected===null)throw Error('请先点击当前行动方的一枚棋子。');
    const oldLength=state.history.length,oldCursor=state.cursor;
    const remaining=oldLength-oldCursor;
    if(remaining>0&&targets.includes(node)&&!confirm(`当前复盘至第 ${oldCursor} 步。走这步会替换后续 ${remaining} 步。继续落子？`)){
      tell('已取消落子。可继续选择目的地。');
      return;
    }
    state=await command({op:'play',seat,from:selected,to:node});selected=null;targets=[];
    tell(oldCursor<oldLength?'已合法落子，原后续分支已替换。':'Rust 已校验并执行本步。');
  });
}
$('quick-start').onclick=()=>act(async()=>{
  if(!state||state.live)return;
  if((draft.length||state.history.length||state.variation_tree||state.has_session&&!state.computer)&&!confirm('开始一盘随机新局？当前会话将被替换。'))return;
  enterComputerGame(await command({op:'quick_start',human_seat:Number($('quick-seat').value),mode:$('quick-mode').value}));
  replayDocument++;
});
async function forkGame(at){
  if(!state?.has_session||editing||state.live)return;
  return act(async()=>{
    enterComputerGame(await command({op:'fork_game',at,human_seat:state.dark?.perspective??seat,mode:state.dark?'dark':'open'}));
    tell(at==='opening'?'已按原布阵建立变例。':'已从当前局面建立变例。');
  });
}
$('fork-opening').onclick=()=>forkGame('opening');
$('fork-cursor').onclick=()=>forkGame('cursor');
$('restore-replay').onclick=()=>act(async()=>{
  if(!state?.branch||state.live)return;
  showReplayLine(await command({op:'restore_replay'}),true);
  tell(`已返回上级线路第 ${state.cursor} 手。`);
});
$('variation-list').onclick=event=>{
  const branch=event.target.closest('[data-variation-switch],[data-variation-delete]');
  const tree=visibleVariationTree();
  if(!branch||!tree)return;
  if(branch.dataset.variationSwitch!==undefined){
    const id=Number(branch.dataset.variationSwitch);
    if(id===tree.active_id)return;
    return act(async()=>{
      showReplayLine(await command({op:'branch_switch',id}),true);
      tell(id===0?`已切换至主线第 ${state.cursor} 手。`:`已切换至变例 ${id} 的第 ${state.cursor} 手。`);
    });
  }
  const id=Number(branch.dataset.variationDelete);
  return act(async()=>{
    if(!confirm(`删除变例 ${id} 及其子变例？`))return;
    state=await command({op:'branch_delete',id});
    tell(`已删除变例 ${id}。`);
  });
};
$('computer-pause').onclick=()=>{
  if(!state?.computer||state.computer.finished||state.cursor<state.history.length)return;
  computerPaused=!computerPaused;
  tell(computerPaused?'已暂停电脑。可查看走法、复盘或分析。':'已恢复电脑走棋。');
  render();
};
document.addEventListener('close',scheduleComputer,true);
$('board').addEventListener('click',e=>{const n=e.target.closest('[data-node-id]');if(n)clickNode(Number(n.dataset.nodeId));});
$('board').addEventListener('keydown',e=>{if(e.key==='Enter'||e.key===' '){const n=e.target.closest('[data-node-id]');if(n){e.preventDefault();clickNode(Number(n.dataset.nodeId));}}});
$('seats').addEventListener('click',e=>{
  const b=e.target.closest('[data-seat]');
  if(!b)return;
  const id=Number(b.dataset.seat);
  if(!editing&&state.dark)window.VPlayDark?.changePerspective(id);
  else{
    if(darkSetup&&id===darkSetup.perspective&&tool==='unknown')tool='军长';
    selectSeat(id);
  }
});
$('palette').addEventListener('click',e=>{const b=e.target.closest('[data-piece]');if(b&&!busy){tool=b.dataset.piece;render();}});
$('erase').onclick=()=>{tool=null;render();};
$('start').onclick=()=>act(async()=>{await startSession();tell('已开始操作。选择行动方并点击棋子。');});
function enterDarkSetup(fromCurrent){
  darkSetup={perspective:seat,original:{draft,tool,seat,editing}};
  draft=fromCurrent?[]:draft.map(piece=>piece.seat===seat?piece:{...piece,piece:null});
  editing=true;tool='军长';selected=null;targets=[];
  tell(`本方视角为${seatName(seat)}。选其他座位后可放置暗子。`);
  render();
}
$('dark-new').onclick=()=>{
  if(busy||editing||!confirm('开始摆一局新的四暗实战？确认开局时会替换当前会话。'))return;
  enterDarkSetup(true);
};
$('dark-setup-toggle').onclick=()=>{
  if(!editing||busy)return;
  if(darkSetup){
    if(!confirm('取消这次四暗摆局，回到之前的局面？'))return;
    ({draft,tool,seat,editing}=darkSetup.original);
    darkSetup=null;
    tell('已回到之前的局面。');
    render();
  }else enterDarkSetup(false);
};
$('dark-setup-perspective').onchange=event=>{
  if(!darkSetup||draft.length)return;
  darkSetup.perspective=Number(event.currentTarget.value);
  seat=darkSetup.perspective;tool='军长';
  tell(`本方视角为${seatName(seat)}。`);
  render();
};
$('dark-setup-start').onclick=()=>act(async()=>{
  if(!editing||!darkSetup)return;
  if(!$('accept').checked){$('rules').open=true;throw Error('请阅读实验配置并勾选采用。');}
  const perspective=darkSetup.perspective;
  state=await command({op:'dark_setup',perspective,pieces:draft,rules:readRules(),accepted:true});
  replayDocument++;
  editing=false;darkSetup=null;draft=[];seat=perspective;selected=null;targets=[];syncRules();
  tell('四暗实战局已建立。用「录入实战走子」记录观察，或点敌方暗子标记。');
});
$('clear').onclick=()=>{if(!busy&&confirm('清空编辑区全部棋子？尚未保存的摆局会丢失。')){draft=[];selected=null;targets=[];render();tell('编辑棋盘已清空。');}};
$('demo').onclick=()=>act(async()=>{
  if(draft.length&&!confirm('以练习局面替换当前编辑区？'))return;
  const n=(x,y)=>{const node=board.nodes.find(n=>n.x===x&&n.y===y);if(!node)throw Error('本图不含练习局面节点，未生成替代拓扑');return node.id;};
  // Manually authored practice placement on existing nodes; no edges are created.
  const pieces=[{node:n(6,4),seat:0,piece:'军长'},{node:n(6,5),seat:1,piece:'连长'},{node:n(6,6),seat:1,piece:'师长'},{node:n(4,10),seat:0,piece:'工兵'},{node:n(10,5),seat:2,piece:'炸弹'},{node:n(11,6),seat:3,piece:'排长'}];
  draft=(await command({op:'check_position',pieces})).pieces;tell(`练习局面：${seatName(0)}军长可从(6,4)吃(6,5)连长，再吃(6,6)师长。不是实际棋谱。`);
});
$('validate').onclick=()=>act(async()=>{await command({op:'validate_opening',pieces:draft});tell('四家完整初始布阵检查通过。');});
$('opening-export').onclick=()=>act(async()=>{
  if(!editing||darkSetup)return;
  const {template}=await command({op:'export_opening_template',seat,pieces:draft});
  downloadJson(template,`VPlay-布阵-${seatName(seat)}.json`);
  tell(`已导出${seatName(seat)}布阵模板。`);
});
$('opening-import').onclick=()=>{if(editing&&!busy&&!darkSetup)$('opening-file').click();};
$('opening-file').onchange=()=>{
  const input=$('opening-file'),file=input.files[0];
  input.value='';
  if(!file||!editing||darkSetup)return;
  return act(async()=>{
    if(file.size>maxFileBytes)throw Error('布阵模板超过 4 MB 限制。');
    const raw=await file.text();
    let template;
    try{template=JSON.parse(raw.replace(/^\uFEFF/,''));}
    catch{throw Error('文件不是有效的 JSON 布阵模板。');}
    const otherPieces=draft.filter(p=>p.seat!==seat);
    const {pieces}=await command({op:'import_opening_template',seat,template});
    const otherNodes=new Set(otherPieces.map(p=>p.node));
    if(pieces.some(p=>otherNodes.has(p.node)))throw Error('模板棋位已有其他方棋子。请先移开占位棋子。');
    const checked=await command({op:'check_position',pieces:[...otherPieces,...pieces]});
    if(draft.some(p=>p.seat===seat)&&!confirm(`导入会替换${seatName(seat)}当前的布阵。继续导入？`)){
      tell('已取消导入。');
      return;
    }
    draft=checked.pieces;
    tell(`已导入${seatName(seat)}布阵，共 ${pieces.length} 子。`);
  });
};
$('edit').onclick=()=>{if(busy||state.live||state.dark||state.jgs||!confirm('以当前画面编辑新局面？开始操作后旧历史将被替换，请先保存需要的旧棋局。'))return;editing=true;draft=structuredClone(state.pieces);selected=null;targets=[];syncRules();render();tell('已回到编辑；当前画面作为新局面的草稿，旧存档文件不变。');};
async function seek(cursor){
  if(editing||!state?.has_session||followsLatest(state.live)||cursor<0||cursor>state.history.length||cursor===state.cursor)return;
  await act(async()=>{
    state=await command({op:'seek',cursor});
    selected=null;targets=[];
    if(state.computer&&cursor===state.history.length)seat=state.computer.human_seat;
    else if(state.jgs&&!state.dark)seat=replaySeat(state);
    tell(`复盘至第 ${cursor} 步。`);
  });
}
$('undo').onclick=()=>state.computer?act(async()=>{
  state=await command({op:'computer_undo'});selected=null;targets=[];
  seat=state.computer.human_seat;
  tell(`已回到第 ${state.cursor} 手，你可以重新选择走法。`);
}):seek(state.cursor-1);
$('prev').onclick=()=>seek(state.cursor-1);
$('redo').onclick=$('next').onclick=()=>seek(state.cursor+1);
$('first').onclick=()=>seek(0);$('last').onclick=()=>seek(state.history.length);
$('timeline').onchange=()=>seek(Number($('timeline').value));
$('history').onclick=e=>{const b=e.target.closest('[data-cursor]');if(b&&!editing)seek(Number(b.dataset.cursor));};
window.addEventListener('keydown',event=>{
  if(editing||busy||!state?.has_session||followsLatest(state.live)||event.defaultPrevented||event.altKey||event.ctrlKey||event.metaKey||event.shiftKey)return;
  if(event.target.isContentEditable||event.target.closest?.('input,textarea,select,dialog'))return;
  const steps={ArrowLeft:state.cursor-1,ArrowRight:state.cursor+1,Home:0,End:state.history.length};
  if(!Object.hasOwn(steps,event.key))return;
  event.preventDefault();
  seek(steps[event.key]);
});
$('reset').onclick=()=>act(async()=>{if(state.live||state.dark||state.jgs||!confirm('恢复本局初始摆局并清空走棋历史？请先保存需要的历史。'))return;state=await command({op:'reset'});replayDocument++;selected=null;targets=[];tell('已恢复初始局面，历史已清空。');});
function downloadJson(value,filename){
  const data=JSON.stringify(value,null,2)+'\n';
  const url=URL.createObjectURL(new Blob([data],{type:'application/json'}));
  const link=document.createElement('a');
  link.href=url;link.download=filename;link.click();
  setTimeout(()=>URL.revokeObjectURL(url),1000);
}
$('save').onclick=()=>act(async()=>{
  if($('save').disabled)return;
  const variationTree=visibleVariationTree();
  if(editing)await startSession(false);
  downloadJson(await request('/api/save'),state.live?'四国军棋-VPlay-跟随快照.json':variationTree?'四国军棋-VPlay-变例树.json':'四国军棋-VPlay-棋局.json');
  tell(state.live?'已请求保存当前棋谱快照。':variationTree?'已请求保存变例树。':'已请求保存独立 JSON 存档。');
});
$('load').onchange=()=>act(async()=>{
  const file=$('load').files[0];if(!file)return;
  try{
    if(state.live)throw Error('请先断开棋谱跟随。');
    if(file.size>maxFileBytes)throw Error('存档超过4MB限制');
    if((draft.length||state.history.length||state.dark||state.jgs||state.variation_tree)&&!confirm('加载棋局将替换当前会话，是否继续？'))return;
    showReplayLine(await command({op:'load',json:await file.text()}),true);
    replayDocument++;
    tell(`已由 Rust 完整重放并加载 ${file.name}，共 ${state.history.length} 步。实验配置来自存档。`);
  }finally{$('load').value='';}
});
$('jgs-import').onclick=()=>{if(state&&!busy&&!state.live)$('jgs-file').click();};
$('jgs-file').onchange=()=>{
  const input=$('jgs-file'),file=input.files[0];
  input.value='';
  if(!file||!state)return;
  return act(async()=>{
    if(state.live)throw Error('请先断开棋谱跟随。');
    if(file.size>128*1024)throw Error('JGS 棋谱超过 128 KiB。');
    if((draft.length||state.history.length||state.dark||state.jgs||state.variation_tree)&&!confirm('导入棋谱将替换当前会话，是否继续？'))return;
    const bytes=Array.from(new Uint8Array(await file.arrayBuffer()));
    state=await command({op:'import_jgs',bytes,name:file.name,perspective:seat});
    replayDocument++;
    editing=false;darkSetup=null;draft=[];seat=state.dark?.perspective??seat;selected=null;targets=[];syncRules();
    const moves=state.jgs?.decoded_moves??state.history.length;
    tell(`已导入 ${file.name}，共可复盘 ${moves} 手。当前为${seatName(seat)}视角。`);
  });
};
for(const id of Object.keys(ruleFields))$(id).onchange=()=>{$('accept').checked=false;render();};
$('help').onclick=()=>$('help-dialog').showModal();$('close-help').onclick=()=>$('help-dialog').close();
let zoom=100;
function setZoom(value){zoom=value;$('board').dataset.zoom=String(zoom);$('zoom-label').textContent=zoom===100?'自适应':`${zoom}%`;}
$('zoom-in').onclick=()=>setZoom(Math.min(200,zoom+25));$('zoom-out').onclick=()=>setZoom(Math.max(100,zoom-25));$('zoom-fit').onclick=()=>setZoom(100);
$('show-rules').onclick=()=>{$('rules').open=true;$('rules').scrollIntoView({block:'nearest'});};
async function liveOperation(run){
  while(busy)await new Promise(resolve=>window.addEventListener('vplay:render',resolve,{once:true}));
  busy=true;
  try{return await run();}
  finally{busy=false;render();}
}
function applyLiveFeed(feed){
  return liveOperation(async()=>{
    if(!state)throw Error('本机棋盘尚未就绪。');
    if(state.dark||state.jgs||state.computer||darkSetup)throw Error('请先返回明牌工作区。');
    const starting=!state.live;
    const next=await command({op:starting?'live_start':'live_update',feed});
    if(starting){
      localBeforeLive={draft,editing,seat,tool,selected,targets,historyLength:state.history.length,
        rulesOpen:$('rules').open,accepted:$('accept').checked,
        ruleValues:Object.keys(ruleFields).map(id=>[id,$(id).value])};
    }
    state=next;
    editing=false;
    if(followsLatest(state.live)&&state.live.active_seat!=null)seat=state.live.active_seat;
    selected=null;targets=[];
    syncRules();
    if(starting)tell('在线棋谱已连接。可开启新局面自动分析。');
  });
}
function setLiveFollowing(latest){
  return liveOperation(async()=>{
    if(!state?.live||latest===followsLatest(state.live))return;
    state=await command({op:latest?'live_resume':'live_pause'});
    if(latest&&state.live.active_seat!=null)seat=state.live.active_seat;
    tell(latest?'已回到最新收到的一步。':'已暂停看盘，可以回看着法。');
  });
}
function stopLive(){
  return liveOperation(async()=>{
    if(!state?.live)return;
    state=await command({op:'live_stop'});
    syncRules();
    if(localBeforeLive){
      ({draft,editing,seat,tool,selected,targets}=localBeforeLive);
      $('rules').open=localBeforeLive.rulesOpen;
      $('accept').checked=localBeforeLive.accepted;
      for(const [id,value] of localBeforeLive.ruleValues)$(id).value=value;
      localBeforeLive=null;
    }else{
      editing=!state.has_session;
      draft=structuredClone(state.pieces);
      seat=0;selected=null;targets=[];
    }
    tell('已返回本机工作区。');
  });
}
// Analysis may observe a fixed snapshot and request Rust jobs; it cannot apply a move.
window.VPlayBridge={
  request,command,selectSeat,applyLiveFeed,setLiveFollowing,stopLive,
  seek:async cursor=>{
    if(!state)throw Error('尚未开始对局。');
    if(!Number.isInteger(cursor)||cursor<0||cursor>state.history.length)throw Error('复盘手数越界，请重新同步。');
    state=await command({op:'seek',cursor});
    selected=null;targets=[];
    render();
    return state;
  },
  message:tell,
  updateDark:async (body,revision)=>{
    if(!state||busy||editing||state.live||state.revision!==revision)throw Error('局面已变化，请重新选择。');
    return liveOperation(async()=>{
      state=await command(body);
      if(state.dark)seat=state.dark.perspective;
      else if(state.jgs)seat=replaySeat(state);
      selected=null;targets=[];syncRules();
      return state;
    });
  },
  getSnapshot:()=>({state,seat,editing,busy,draft,replayDocument,darkSetup:!!darkSetup,rules:state?(editing?readRules():state.rules):null}),
  ensureSession:async()=>{
    if(busy)throw Error('正在处理棋盘操作，请稍后分析。');
    if(state.dark||darkSetup)throw Error('请使用四暗分析。');
    if(editing){
      busy=true;
      try{await startSession();}
      finally{busy=false;render();}
    }
    return state;
  },
  loadFixture:async fixture=>{
    if(busy)throw Error('正在处理棋盘操作，请稍后载入。');
    if(state?.live)throw Error('请先断开棋谱跟随。');
    if(state?.dark||state?.jgs||darkSetup)throw Error('请先返回明牌工作区。');
    if(!$('accept').checked){$('rules').open=true;throw Error('请先阅读并勾选采用本地实验配置，再载入固定题目。');}
    if((draft.length||state.history.length||state.variation_tree)&&!confirm('以人工固定题目替换当前局面和历史？请先保存需要的棋局。'))return false;
    busy=true;
    try{
      const checked=await command({op:'check_position',pieces:fixture.initial_pieces});
      const next=await command({op:'new',pieces:checked.pieces,rules:readRules(),accepted:true});
      state=next;editing=false;draft=[];seat=fixture.root_seat;selected=null;targets=[];syncRules();
      replayDocument++;
      tell(`已载入人工已知身份题目 ${fixture.id}：${fixture.name}。未自动选择分析顺序，未执行走棋。`);
      return true;
    }finally{busy=false;render();}
  }
};
window.addEventListener('beforeunload',e=>{
  const hasLocalWork=state?.live
    ? ((localBeforeLive?.editing&&localBeforeLive.draft.length)||localBeforeLive?.historyLength||state.history.length)
    : ((editing&&draft.length)||state?.dark?.marks?.length||state?.variation_tree||(!state?.jgs&&state?.history.length));
  if(hasLocalWork){e.preventDefault();e.returnValue='';}
});
(async()=>{
  try{
    state=await request('/api/state');board=state.board;catalog=state.catalog;
    editing=!state.has_session&&!state.live;
    if(followsLatest(state.live)&&state.live.active_seat!=null)seat=state.live.active_seat;
    if(state.dark)seat=state.dark.perspective;
    if(state.computer)seat=state.computer.human_seat;
    draft=state.live||state.jgs||state.dark||state.computer?[]:structuredClone(state.pieces);
    syncRules();render();
    tell(state.live?'已恢复最近接收的棋谱局面。':editing?'可直接快速开局，也可导入棋谱或手工摆局。':'已恢复本机运行会话。');
  }catch(e){tell('无法连接本机 Rust 程序：'+e.message,true);}
})();
