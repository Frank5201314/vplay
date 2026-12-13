/* Read-only presentation of actual Rust analysis. No rules, search or scoring run here. */
(function(root,factory){
  const api=factory(typeof module==='object'?require('./player-board.js'):root.PlayerBoard);
  if(typeof module==='object')module.exports=api;
  else{
    root.AnalysisPanel=api;
    const ready=()=>api.mount(root.VPlayBridge);
    if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',ready,{once:true});else ready();
  }
})(globalThis,function(playerBoard){
  'use strict';
  const {boardSvg,esc,seatName,fallbackSeats}=playerBoard;
  const MAX_DEPTH=10,MAX_BUDGET=5_000_000,STANDARD_TIME_MS=5_000;
  const pair=(a,b)=>a<b?`${a}:${b}`:`${b}:${a}`;
  const numeric=value=>typeof value==='number'&&Number.isFinite(value);
  const value=value=>numeric(value)?String(value):'—';
  const signed=n=>numeric(n)?`${n>0?'+':''}${n}`:'—';
  const unwrap=raw=>raw&&Object.hasOwn(raw,'analysis')?raw.analysis:raw;
  const actionKey=action=>JSON.stringify([action?.seat,action?.from,action?.to,action?.kind,action?.path]);
  const ruleLabels={equal_rank_both_die:'同级相遇的战果',commander_death_reveals_flag:'司令阵亡后的亮旗处理',flag_capture_adjudication:'吃军旗与灭家后续',no_legal_moves_adjudication:'无棋可走时的判负及回合处理',defeated_position_adjudication:'已判负棋子的后续处理',allow_multiple_arcs:'连续多段弧线'};
  function readableError(text){
    const match=/UnresolvedRule\(([^)]+)\)/.exec(text);
    if(!match)return text;
    if(match[1]==='allow_multiple_arcs')return '多段弧线规则尚未确认，分析已停止。请先保存原棋局，再返回编辑明确选择“仅一次弧线”，开始新人工局面后分析；软件没有改写原存档。';
    return `规则尚未确认：${ruleLabels[match[1]]||match[1]}。该分支已停止，未假设战果。`;
  }
  function displayedCandidates(report){
    if(!(report?.completed_depth>0))return [];
    const top=(report.candidates||[]).slice(0,3),keys=new Set(top.map(candidate=>actionKey(candidate.action)));
    return top.concat((report.root_scores||[]).filter(candidate=>!keys.has(actionKey(candidate.action))));
  }
  function canPreview(report){
    return Number.isSafeInteger(report?.id)&&report.completed_depth>0&&
      ['running','completed','budget_exhausted','time_exhausted','cancelled'].includes(report.status);
  }
  function bestMoveLabel(report){
    const coverage=report?.coverage;
    return coverage&&(coverage.root_blocked>0||coverage.root_evaluated<coverage.root_total)
      ?'已评分着法中最佳':'最佳走法';
  }
  function stopCommand(report){
    return Number.isSafeInteger(report?.id)?{op:'analysis_stop',id:report.id}:{op:'analysis_stop'};
  }
  function replayComparison({state,seat,editing},report){
    const move=!editing&&state?.history?.[state.cursor];
    if(!move)return null;
    const comparison={move,step:state.cursor+1};
    if(seat!==move.seat)return {...comparison,status:'other_seat'};
    if(!report||report.revision!==state.revision||report.parameters?.root_seat!==seat||
       report.status==='stale'||report.status==='failed'){
      return {...comparison,status:'ready'};
    }
    const sameMove=action=>action?.seat===move.seat&&action.from===move.from&&action.to===move.to;
    const scores=displayedCandidates(report);
    const index=scores.findIndex(candidate=>sameMove(candidate.action));
    if(index>=0){
      const score=scores[index].score;
      const highest=Math.max(...scores.map(candidate=>candidate.score));
      return {...comparison,status:'scored',index,score,depth:report.completed_depth,
        count:scores.length,gap:highest-score,
        rank:1+scores.filter(candidate=>candidate.score>score).length,
        tied:scores.filter(candidate=>candidate.score===score).length>1};
    }
    const blocked=(report.blocked||[]).find(branch=>sameMove(branch.action));
    if(blocked)return {...comparison,status:'blocked',field:blocked.field};
    return {...comparison,status:report.status==='running'?'running':'unscored'};
  }
  // 错因归类：只用报告里真实存在的字段，不做主观推测。
  // 每条判定都对应引擎算出来的具体事实，不引入新的假设。
  function verdictOf(report,comparison){
    if(comparison?.status!=='scored')return null;
    const scores=displayedCandidates(report);
    const sameMove=action=>action?.seat===comparison.move.seat&&action.from===comparison.move.from&&action.to===comparison.move.to;
    const played=scores.find(candidate=>sameMove(candidate.action));
    const best=scores[0];
    if(!played||!best)return null;
    const gap=best.score-played.score;
    const playedGain=played.immediate_gain??0;
    const bestGain=best.immediate_gain??0;
    const recapture=Math.max(played.counter_capture?.best_loss??0,played.counter_capture?.loss??0);
    let code,tags=[];
    if(gap===0){code='best';}
    else if(playedGain>0&&recapture>0){
      code='recaptured';
      tags.push({label:'贪吃被反吃',note:`吃子 +${playedGain}，但这一手会被反吃 −${recapture}`});
    }else if(playedGain<0){
      code='loses_piece';
      tags.push({label:'无谓送子',note:`这一手自己损失 ${-playedGain} 点子力`});
    }else if(bestGain>0&&playedGain<=0){
      code='missed_capture';
      tags.push({label:'漏吃子',note:`最佳走法可以吃 +${bestGain}，实战没有吃`});
    }else{
      code='worse';
      tags.push({label:'次优选择',note:`比最佳走法低 ${gap} 分`});
    }
    return {code,rank:comparison.rank,count:comparison.count,gap,depth:comparison.depth,tags,
      label:tags[0]?.label??'最佳',
      severity:code==='best'?'best':(code==='worse'?'warn':'bad')};
  }
  function readOrder(values,rootSeat){
    if(values.length!==4||values.some(v=>v===''||v===null||v===undefined))throw Error('请明确选择分析中的四方行动顺序。');
    const order=values.map(Number);
    if(order.some(v=>!Number.isInteger(v)||v<0||v>3))throw Error('分析顺序只能使用座位0至3。');
    if(new Set(order).size!==4)throw Error('四方行动顺序必须不重复地包含座位0、1、2、3。');
    if(order[0]!==rootSeat)throw Error('顺序第一位必须是左侧选择的当前行动方。');
    return order;
  }
  function orderFromSeat(values,seat){
    const order=readOrder(values,Number(values[0]));
    const begin=order.indexOf(seat);
    if(begin<0)throw Error('棋谱行动方超出座位范围。');
    return order.slice(begin).concat(order.slice(0,begin));
  }
  function automaticOrder(values,target){
    try{return {order:orderFromSeat(values,target.seat),source:'local'};}
    catch(error){
      if(target.kind==='live'&&Array.isArray(target.turnOrder)){
        try{return {order:orderFromSeat(target.turnOrder,target.seat),source:'feed'};}
        catch{/* Use the local configuration error if neither order is valid. */}
      }
      throw error;
    }
  }
  function formatElapsed(ms){return numeric(ms)&&ms>=0?`${(ms/1000).toFixed(3)} 秒`:'—';}
  function routeHighlightKeys(action,drawing){
    const path=action.path;
    if(!Array.isArray(path)||path.length<2||path[0]!==action.from||path.at(-1)!==action.to||path.some(id=>!Number.isInteger(id)))throw Error('此建议缺少完整的 Rust 验证路径。');
    const steps=new Set(path.slice(1).map((to,i)=>pair(path[i],to))),covered=new Set(),rails=[],roads=[];
    if(action.kind!=='road'&&action.kind!=='rail')throw Error('此建议的路径类型未知，未生成替代线路。');
    for(const edge of drawing.rails||[]){
      const source=edge.source_edges||[];
      if(source.length&&source.every(([a,b])=>steps.has(pair(a,b)))){
        rails.push(pair(edge.from,edge.to));source.forEach(([a,b])=>covered.add(pair(a,b)));
      }
    }
    if(action.kind==='road')for(const edge of drawing.roads||[]){
      const source=edge.source_edges||[[edge.from,edge.to]];
      if(source.length&&source.every(([a,b])=>steps.has(pair(a,b)))){
        roads.push(pair(edge.from,edge.to));source.forEach(([a,b])=>covered.add(pair(a,b)));
      }
    }
    if([...steps].some(step=>!covered.has(step)))throw Error('验证路径与现有显示线路不一致，已拒绝高亮。');
    return {rails,roads};
  }
  function candidateHtml(candidate,index,coord,seats,evaluationVersion,allowPreview=false,{movingPiece='',quickPreview=false}={}){
    const a=candidate.action||{},b=candidate.breakdown||{},risk=candidate.counter_capture||{};
    const riskText=!risk.searched_enemy_reply?'尚未搜索到敌方应手，不能判断反吃。':risk.loss>0?`主变化中本步移动的棋子被反吃，损失 ${value(risk.loss)} 分。`:'主变化中这枚棋子未被反吃。';
    const breakdown=[['子力',b.material],['铁路机动',b.rail_mobility],['队友接应',b.cooperation],['行营项',b.camps]];
    if(evaluationVersion==='open-center-pressure-v2'||numeric(b.tactical_pressure)||numeric(b.center_control)){
      breakdown.push(['战术压制',b.tactical_pressure??0],['中央控制',b.center_control??0]);
    }
    const pv=(candidate.pv||[]).map((p,i)=>{
      const action=p.action||p;
      const losses=(p.losses||[]).map(t=>`${seatName(seats,t.seat)} ${t.piece} −${t.value}`).join('、');
      return `<li>${i+1}. ${esc(seatName(seats,action.seat))} ${esc(coord(action.from))} → ${esc(coord(action.to))} <small>子力变化 ${esc(signed(p.material_delta))}${losses?'；'+esc(losses):''}</small></li>`;
    }).join('');
    const firstLosses=(candidate.pv?.[0]?.losses||[]).map(t=>`${seatName(seats,t.seat)} ${t.piece}（${t.value}）`).join('、');
    const preview=allowPreview&&candidate.pv?.length
      ? `<button class="text-button" type="button" data-analysis-preview="${index}">推演预览</button>`
      : '';
    const origin=movingPiece?`${movingPiece} ${coord(a.from)}`:coord(a.from);
    return `<article class="analysis-candidate"><button class="analysis-select" data-analysis-candidate="${index}" data-analysis-from="${esc(a.from)}" data-analysis-to="${esc(a.to)}" aria-pressed="false"><span class="analysis-rank">${index+1}</span><span>${esc(origin)} → ${esc(coord(a.to))}<small>${esc(seatName(seats,a.seat))} · ${a.kind==='rail'?'铁路':'公路'} · 点击仅高亮</small></span><strong>${esc(signed(candidate.score))}<small>启发式分</small></strong></button><p class="analysis-reason">${firstLosses?`首步消失：${esc(firstLosses)}。`:''}本步子力收益 ${esc(signed(candidate.immediate_gain))}；${esc(riskText)}</p>${quickPreview?preview:''}<details><summary>评分分项与实际推演</summary><dl class="analysis-breakdown">${breakdown.map(([name,n])=>`<div><dt>${name}</dt><dd>${esc(signed(n))}</dd></div>`).join('')}<div class="analysis-total"><dt>叶节点合计</dt><dd>${esc(signed(b.total))}</dd></div></dl><ol class="analysis-pv">${pv||'<li>本结果未提供后续主变化。</li>'}</ol>${quickPreview?'':preview}<p class="muted">验证节点序列：${esc((a.path||[]).join(' → '))}</p></details></article>`;
  }
  function mount(bridge){
    const $=id=>document.getElementById(id);
    if(!bridge||!$('analysis-panel'))return;
    let result=null,selected=-1,generation=0,pollTimer=null,fingerprint=null,fixtures=[],initialized=false,pendingStop=Promise.resolve(),starting=false;
    const verdictsByLine=new Map();
    let replayDocument;
    let fixtureDocument=null;
    const candidateMarkup=new Map();
    const auto=$('live-auto-analysis'),replayAuto=$('analysis-replay-auto-toggle');
    const previewBranch=$('analysis-preview-branch');
    const standardRules=$('analysis-standard-rules');
    const configuredContacts=$('analysis-configured-contacts'),commanderPolicy=$('analysis-commander-policy');
    let autoTimer=null,lastAutoKey=null;
    const previewDialog=$('analysis-preview-dialog'),previewBoard=$('analysis-preview-board');
    let preview=null,previewSerial=0;
    const statusNames={running:'正在计算',completed:'本次计算完成',cancelled:'已停止',budget_exhausted:'已用完固定节点预算',time_exhausted:'已达到时间预算',blocked:'受规则边界阻塞',failed:'计算失败',stale:'局面已变化，建议失效'};
    function say(text,error=false){$('analysis-message').textContent=text;$('analysis-message').classList.toggle('error',error);}
    function snapshot(){return bridge.getSnapshot();}
    const orderControls=$('analysis-order-controls');
    const orderLabel=$('analysis-order-label');
    const orderValues=()=>snapshot().state?.computer?.turn_order??[0,1,2,3].map(i=>$('analysis-order-'+i).value);
    function showOrder(order){order.forEach((seat,i)=>{$('analysis-order-'+i).value=String(seat);});}
    const atLiveHead=s=>s.state?.live&&s.state.live.following_latest!==false;
    const legacyPosition=s=>Boolean(s.state?.live||s.state?.computer||(fixtureDocument!==null&&s.replayDocument===fixtureDocument));
    const standardSearch=s=>standardRules.checked&&!configuredContacts.checked&&!legacyPosition(s);
    function searchSettings(s){
      const max_depth=Number($('analysis-depth').value);
      if(!Number.isInteger(max_depth)||max_depth<1||max_depth>MAX_DEPTH)throw Error(`搜索深度只能为 1 至 ${MAX_DEPTH} 层。`);
      if(standardSearch(s))return {rules_profile:'standard',time_ms:STANDARD_TIME_MS,max_depth};
      const node_budget=Number($('analysis-budget').value);
      if(!Number.isInteger(node_budget)||node_budget<1000||node_budget>MAX_BUDGET)throw Error('节点预算需为 1000 至 5000000 的整数。');
      const settings={max_depth,node_budget};
      if(s.state?.computer){
        settings.configured_contacts=true;
      }else if(configuredContacts.checked){
        settings.configured_contacts=true;
        if(commanderPolicy.value==='true'||commanderPolicy.value==='false')settings.commander_reveals=commanderPolicy.value==='true';
      }
      return settings;
    }
    function replayAvailable(s){
      return !atLiveHead(s)&&!s.editing&&!s.state?.dark&&!s.darkSetup&&s.state?.history?.length>0;
    }
    function automaticTarget(s){
      const {state}=s;
      if(!state||s.editing||state.dark||s.darkSetup)return null;
      if(atLiveHead(s)){
        const {active_seat:seat,turn_order:turnOrder,game_id}=state.live;
        if(!auto?.checked||!Number.isInteger(seat)||seat<0||seat>3)return null;
        return {kind:'live',seat,turnOrder,key:JSON.stringify(['live',game_id,state.revision,seat])};
      }
      const move=state.history?.[state.cursor];
      if(!replayAuto?.checked||!move||!replayAvailable(s))return null;
      return {kind:'replay',seat:move.seat,key:JSON.stringify(['replay',state.revision,state.cursor,move.seat])};
    }
    function scheduleAutomaticAnalysis(){
      if(window.VPlayReviewing)return;
      const target=automaticTarget(snapshot());
      if(!target){
        if(autoTimer!==null)clearTimeout(autoTimer);
        autoTimer=null;
        lastAutoKey=null;
        return;
      }
      if(autoTimer!==null||target.key===lastAutoKey)return;
      autoTimer=setTimeout(async()=>{
        autoTimer=null;
        const s=snapshot(),current=automaticTarget(s);
        if(!current||current.key===lastAutoKey)return;
        if(starting||s.busy){scheduleAutomaticAnalysis();return;}
        lastAutoKey=current.key;
        if(result?.status==='running'&&result.parameters?.root_seat===current.seat)return;
        try{
          const order=standardSearch(s)?undefined:automaticOrder(orderValues(),current).order;
          if(s.seat!==current.seat&&!bridge.selectSeat?.(current.seat))throw Error('无法选择当前行动方。');
          if(result?.status==='running')invalidate('');
          await start({target:current,order});
        }catch(error){
          say(`${current.kind==='live'?'在线':'逐手'}分析等待设置。 ${error.message}`);
        }
      },150);
    }
    function signature(s){return s.state?JSON.stringify([s.state.revision,s.seat,s.editing,s.editing?s.draft:null,s.editing?s.rules:null]):null;}
    function coord(id){const node=snapshot().state?.board.nodes.find(n=>n.id===id);return node?`(${node.x},${node.y})`:`节点${id}`;}
    function clearHighlight(){
      for(const element of $('board').querySelectorAll('.analysis-route,.analysis-source,.analysis-target'))element.classList.remove('analysis-route','analysis-source','analysis-target');
      const suggestionLayer=$('board').querySelector('.analysis-suggestion-layer');
      if(suggestionLayer)suggestionLayer.innerHTML='';
      for(const button of document.querySelectorAll('[data-analysis-candidate]'))button.setAttribute('aria-pressed','false');
    }
    function paintRoute(board,action,drawing){
      const keys=routeHighlightKeys(action,drawing);
      for(const key of keys.rails)board.querySelector(`[data-rail-edge="${key}"][data-source-edges]`)?.classList.add('analysis-route');
      for(const key of keys.roads)board.querySelector(`[data-road-edge="${key}"]`)?.classList.add('analysis-route');
      board.querySelector(`[data-node-id="${action.from}"]`)?.classList.add('analysis-source');
      board.querySelector(`[data-node-id="${action.to}"]`)?.classList.add('analysis-target');
    }
    // 引擎首选着法：把起点、终点和分数直接画在棋盘上，
    // 不用先点候选再去找那条线路。只画不落子。
    function paintSuggestion(board,candidate){
      const svg=board.querySelector('svg');
      if(!svg||!candidate?.action)return;
      const layer=svg.querySelector('.analysis-suggestion-layer');
      if(!layer)return;
      const positions=new Map((snapshot().state?.layout?.positions??[]).map(p=>[p.node_id,p]));
      const from=positions.get(candidate.action.from),to=positions.get(candidate.action.to);
      if(!from||!to)return;
      const dx=to.x-from.x,dy=to.y-from.y,len=Math.hypot(dx,dy)||1;
      const ux=dx/len,uy=dy/len;
      const x1=from.x+ux*24,y1=from.y+uy*18,x2=to.x-ux*30,y2=to.y-uy*24;
      const cx=(x1+x2)/2-uy*14,cy=(y1+y2)/2+ux*14;
      layer.innerHTML=`<defs><marker id="vplay-suggestion-head" markerWidth="8" markerHeight="8" refX="6.5" refY="4" orient="auto"><path class="analysis-suggestion-head" d="M0,0 L7,4 L0,8 Z"/></marker></defs>`
        +`<path class="analysis-suggestion-line" d="M${x1},${y1} Q${cx},${cy} ${x2},${y2}" marker-end="url(#vplay-suggestion-head)"/>`
        +`<g class="analysis-suggestion-badge" transform="translate(${to.x},${to.y-31})"><rect x="-27" y="-12" width="54" height="23" rx="11"/><text x="0" y="4">${signed(candidate.score)}</text></g>`;
    }
    function highlight(notify=false){
      clearHighlight();
      const list=displayedCandidates(result);
      const chosen=list[selected];
      if(!chosen){
        // 没有手动选中候选时，棋盘直接显示引擎首选着法。
        paintSuggestion($('board'),list[0]);
        return;
      }
      try{
        const action=chosen.action;
        paintRoute($('board'),action,snapshot().state.drawing);
        document.querySelector(`[data-analysis-candidate="${selected}"]`)?.setAttribute('aria-pressed','true');
        if(notify)say('已高亮 Rust 验证路径；没有落子，棋局与历史保持不变。');
      }catch(error){selected=-1;say(error.message,true);}
    }
    function resetPreview(){
      previewSerial++;
      preview=null;
      previewBoard.innerHTML='';
      $('analysis-preview-controls').hidden=true;
      $('analysis-preview-branch-label').hidden=true;
      if(previewDialog.open)previewDialog.close();
    }
    function showFrame(index){
      if(!preview||!Number.isInteger(index)||index<0||index>=preview.frames.length)return;
      preview.index=index;
      const {action,pieces,material_delta}=preview.frames[index];
      const {layout,drawing,seats}=snapshot().state;
      const last=preview.frames.length-1;
      const slider=$('analysis-preview-slider');
      slider.max=String(last);
      slider.value=String(index);
      $('analysis-preview-prev').disabled=index===0;
      $('analysis-preview-next').disabled=index===last;
      let detail='起始局面';
      if(action){
        const total=preview.frames.slice(1,index+1).reduce((sum,frame)=>sum+frame.material_delta,0);
        detail=`${seatName(seats,action.seat)} ${coord(action.from)} → ${coord(action.to)} · 本步团队子力 ${signed(material_delta)} · 累计 ${signed(total)}`;
      }
      try{
        previewBoard.innerHTML=boardSvg(layout,drawing,pieces,null,[],null,seats);
        if(action)paintRoute(previewBoard,action,drawing);
        $('analysis-preview-status').textContent=`${index} / ${last} · ${detail}`;
      }catch(error){
        $('analysis-preview-status').textContent=`${index} / ${last} · ${detail}。 ${error.message}`;
      }
    }
    async function openPreview(index,retries=0){
      const candidate=displayedCandidates(result)[index];
      if(!canPreview(result)||!candidate?.pv?.length)return;
      const {id,completed_depth:depth}=result;
      const {from,to}=candidate.action;
      const revision=snapshot().state.revision,serial=++previewSerial;
      const current=()=>previewSerial===serial&&previewDialog.open&&snapshot().state?.revision===revision&&result?.id===id;
      preview=null;
      previewBoard.innerHTML='';
      $('analysis-preview-controls').hidden=true;
      const label=`${coord(from)} → ${coord(to)}`;
      $('analysis-preview-summary').textContent=label;
      $('analysis-preview-status').textContent='正在读取 Rust 验证的推演。';
      const previewable=displayedCandidates(result)
        .map((item,position)=>({item,position}))
        .filter(({item,position})=>(position<3||position===index)&&item.pv?.length);
      previewBranch.innerHTML=previewable.map(({item,position})=>
        `<option value="${esc(actionKey(item.action))}">${position===0?bestMoveLabel(result):'变招 '+position} · ${esc(coord(item.action.from))} → ${esc(coord(item.action.to))}</option>`
      ).join('');
      previewBranch.value=actionKey(candidate.action);
      $('analysis-preview-branch-label').hidden=previewable.length<2;
      if(!previewDialog.open)previewDialog.showModal();
      try{
        const response=await bridge.command({op:'analysis_preview',id,depth,from,to});
        if(!current())return;
        const {frames,depth:confirmedDepth}=response;
        if(response.id!==id||confirmedDepth!==depth||!Array.isArray(frames)||frames.length<2||frames[0].action!==null||
          frames.some(frame=>!Array.isArray(frame.pieces)||!numeric(frame.material_delta))){
          throw Error('推演返回的深度或局面帧无效。');
        }
        preview={frames,index:0};
        $('analysis-preview-summary').textContent=`分析深度 ${confirmedDepth} 层 · ${label}`;
        $('analysis-preview-controls').hidden=false;
        showFrame(0);
      }catch(error){
        if(!current())return;
        // The backend may publish the next completed layer between displaying
        // this candidate and validating its preview request.
        if(retries<2){
          try{
            const latest=unwrap(await bridge.request('/api/analysis'));
            if(!current())return;
            if(latest?.id===id&&latest.revision===revision&&latest.completed_depth>depth){
              const updated=displayedCandidates(latest).findIndex(item=>item.action.from===from&&item.action.to===to);
              acceptResult(latest);
              draw();
              if(updated>=0&&canPreview(latest))return openPreview(updated,retries+1);
              $('analysis-preview-status').textContent='这步在更新后的深度暂无可预演线路。';
              return;
            }
          }catch{/* Keep the original preview error when refreshing fails. */}
        }
        if(current())$('analysis-preview-status').textContent=readableError(error.message);
      }
    }
    previewBranch.onchange=()=>{
      const index=displayedCandidates(result).findIndex(item=>actionKey(item.action)===previewBranch.value);
      if(index>=0)openPreview(index);
    };
    $('analysis-preview-close').onclick=resetPreview;
    // 整局讲评：逐手重建局面并分析，把每一手的判定与错因一次性积累下来。
    // 逐手分析（自动档）在讲评期间必须让路，否则两边会互相抢占分析任务。
    async function reviewWhole(){
      if(window.VPlayReviewing)return;
      const first=snapshot();
      const history=first.state?.history??[];
      if(!history.length){say('当前没有可复盘的棋步。',true);return;}
      if(first.state?.dark){say('整局讲评要在明牌视图下做，请先切换到明牌。',true);return;}
      let settings;
      try{settings=searchSettings(first);}catch(error){say(error.message,true);return;}
      const seats=history.map(move=>move.seat),base=[];
      for(const seat of seats){if(!base.includes(seat))base.push(seat);}
      for(const seat of [0,1,2,3]){if(!base.includes(seat))base.push(seat);}
      window.VPlayReviewing=true;
      const restore=first.state.cursor,found=[],progress=$('analysis-review-progress');
      progress.hidden=false;$('analysis-review-cancel').hidden=false;
      try{
        if(result?.status==='running')await bridge.command(stopCommand(result));
        for(let index=0;index<history.length;index++){
          if(window.VPlayReviewCancel)break;
          const move=history[index],seat=move.seat,at=base.indexOf(seat);
          const order=base.slice(at).concat(base.slice(0,at));
          await bridge.seek(index);
          const current=snapshot();
          const options={op:'analysis_start',revision:current.state.revision,root_seat:seat,...settings};
          if(settings.rules_profile!=='standard')options.order=order;
          let report=unwrap(await bridge.command(options));
          while(report?.status==='running'){
            await new Promise(resolve=>setTimeout(resolve,15));
            report=unwrap(await bridge.request('/api/analysis'));
          }
          const scores=displayedCandidates(report);
          const hit=scores.findIndex(candidate=>candidate.action.seat===move.seat&&candidate.action.from===move.from&&candidate.action.to===move.to);
          if(hit>=0){
            const score=scores[hit].score;
            const highest=Math.max(...scores.map(candidate=>candidate.score));
            const comparison={status:'scored',move,step:index+1,index:hit,score,depth:report.completed_depth,
              count:scores.length,gap:highest-score,
              rank:1+scores.filter(candidate=>candidate.score>score).length,
              tied:scores.filter(candidate=>candidate.score===score).length>1};
            const verdict=verdictOf(report,comparison);
            if(verdict)found.push([index,{...verdict,step:index+1,move}]);
          }
          progress.textContent=`整局讲评 ${index+1} / ${history.length} 手 · 已判定 ${found.length} 手`;
        }
        await bridge.seek(restore);
        const line=currentVerdicts(snapshot());
        for(const [index,verdict] of found)line.set(index,verdict);
        drawVerdicts();
        say(window.VPlayReviewCancel
          ?`整局讲评已取消，已判定 ${found.length} 手。`
          :`整局讲评完成：${history.length} 手里判定 ${found.length} 手。`);
      }catch(error){say(readableError(error.message),true);}
      finally{
        window.VPlayReviewing=false;window.VPlayReviewCancel=false;
        progress.hidden=true;$('analysis-review-cancel').hidden=true;
        draw();
      }
    }
    $('analysis-review-whole').onclick=()=>{window.VPlayReviewCancel=false;return reviewWhole();};
    $('analysis-review-cancel').onclick=()=>{window.VPlayReviewCancel=true;say('已请求取消，正在收尾…');};
    $('analysis-review-clear').onclick=()=>{currentVerdicts(snapshot()).clear();drawVerdicts();say('已清空当前线路的错手清单。');};
    previewDialog.onclose=()=>{if(!previewDialog.open)resetPreview();};
    $('analysis-preview-prev').onclick=()=>{if(preview)showFrame(preview.index-1);};
    $('analysis-preview-next').onclick=()=>{if(preview)showFrame(preview.index+1);};
    $('analysis-preview-slider').oninput=event=>showFrame(Number(event.currentTarget.value));
    function acceptResult(next){
      if(next?.status==='running'&&next.id===result?.id&&next.completed_depth<result.completed_depth)return;
      const key=selected>=0?displayedCandidates(result)[selected]?.action:null;
      result=next;
      selected=key?displayedCandidates(next).findIndex(candidate=>actionKey(candidate.action)===actionKey(key)):-1;
    }
    function currentVerdicts(s){
      if(replayDocument!==s.replayDocument){
        replayDocument=s.replayDocument;
        verdictsByLine.clear();
      }
      const tree=s.state?.variation_tree;
      if(!s.state?.live){
        const available=new Set((tree?.nodes??[]).map(node=>node.id));
        for(const id of verdictsByLine.keys()){
          if(typeof id==='number'&&id!==0&&!available.has(id))verdictsByLine.delete(id);
        }
      }
      const line=s.state?.live?`live:${s.state.live.game_id}`:tree?.active_id??0;
      if(!verdictsByLine.has(line))verdictsByLine.set(line,new Map());
      return verdictsByLine.get(line);
    }
    // 每条复盘线路保留自己的错手清单。
    function drawVerdicts(){
      const host=$('analysis-review-list');
      if(!host)return;
      const s=snapshot();
      const items=[...currentVerdicts(s).entries()].filter(([index,verdict])=>{
        const move=s.state?.history?.[index];
        return move&&move.seat===verdict.move.seat&&actionKey(move)===actionKey(verdict.move);
      }).sort((a,b)=>a[0]-b[0]);
      $('analysis-review-count').textContent=String(items.length);
      $('analysis-review-clear').hidden=items.length===0;
      if(!items.length){host.innerHTML='<p class="analysis-empty">复盘时逐手分析，这里会累计本局每一手的判定与错因。</p>';return;}
      host.innerHTML=`<ul class="analysis-review-items">${items.map(([index,verdict])=>{
        const move=verdict.move;
        return `<li><button type="button" class="analysis-review-item severity-${verdict.severity}" data-review-step="${index}">
          <span class="analysis-review-step">第 ${verdict.step} 手</span>
          <span class="analysis-review-label">${esc(verdict.label)}</span>
          <span class="analysis-review-detail">${esc(coord(move.from))} → ${esc(coord(move.to))} · 第 ${verdict.rank}/${verdict.count} 名${verdict.gap>0?` · 差 ${verdict.gap}`:' · 与最佳同分'}</span>
          ${verdict.tags.map(tag=>`<small>${esc(tag.label)}：${esc(tag.note)}</small>`).join('')}
        </button></li>`;
      }).join('')}</ul>`;
      for(const button of host.querySelectorAll('[data-review-step]')){
        button.onclick=()=>{bridge.seek(Number(button.dataset.reviewStep)).catch(error=>say(error.message,true));};
      }
    }
    function drawReplay(s){
      const comparison=replayComparison(s,result);
      $('analysis-replay').hidden=!comparison;
      $('analysis-replay-seat').hidden=!bridge.selectSeat||comparison?.status!=='other_seat';
      $('analysis-replay-route').hidden=comparison?.status!=='scored';
      if(!comparison)return;
      const {move,step,status}=comparison;
      if(status==='scored'){
        const verdict=verdictOf(result,comparison);
        if(verdict)currentVerdicts(s).set(step-1,{...verdict,step,move});
      }
      $('analysis-replay-move').textContent=`棋谱第 ${step} 手 · ${seatName(s.state.seats,move.seat)} ${coord(move.from)} → ${coord(move.to)}`;
      let message;
      switch(status){
        case 'other_seat':message='选择棋谱行动方后可分析这一步。';break;
        case 'ready':message='分析当前局面后，这里会对照棋谱落子。';break;
        case 'running':message='等待该着法完成评分。';break;
        case 'blocked':message=`这步触及未决规则（${ruleLabels[comparison.field]||comparison.field||'规则边界'}），暂无评分。`;break;
        case 'unscored':message='当前结果没有这步的可比较评分。';break;
        default:{
          const {depth,count,tied,rank,score,gap}=comparison;
          const best=displayedCandidates(result)[0]?.action;
          message=`深度 ${depth} 层。实战着法在 ${count} 个已评分走法中${tied?'并列':''}第 ${rank}${gap>0?`，距最高分 ${gap}`:'，达到本次最高分'}。`;
          if(gap>0&&best)message+=` ${bestMoveLabel(result)} ${coord(best.from)} → ${coord(best.to)}。`;
        }
      }
      if($('analysis-replay-result').textContent!==message)$('analysis-replay-result').textContent=message;
    }
    function renderCandidateGroups(markup){
      const groups=Object.entries(markup);
      const changed=groups.filter(([id,html])=>candidateMarkup.get(id)!==html);
      if(changed.length===0)return;
      const details=section=>Array.from(section.querySelectorAll('.analysis-candidate'),article=>{
        const button=article.querySelector('[data-analysis-candidate]');
        return [button.dataset.analysisFrom+':'+button.dataset.analysisTo,article.querySelector('details')];
      });
      // Deeper results may replace the markup or re-rank the same move.
      // Retain the details the player opened for that move on this board.
      const expanded=new Set(groups.flatMap(([id])=>details($(id)))
        .filter(([,detail])=>detail?.open).map(([key])=>key));
      for(const [id,html] of changed){
        const section=$(id);
        section.innerHTML=html;
        for(const [key,detail] of details(section)){
          if(detail&&expanded.has(key))detail.open=true;
        }
        candidateMarkup.set(id,html);
      }
    }
    function draw(){
      const s=snapshot(),running=result?.status==='running';
      const practice=Array.isArray(s.state?.computer?.turn_order);
      const standard=standardSearch(s);
      orderControls.hidden=practice||standard;
      orderLabel.hidden=practice||standard;
      standardRules.disabled=legacyPosition(s)||configuredContacts.checked;
      $('analysis-budget').disabled=standard;
      $('analysis-budget-field').hidden=standard;
      $('analysis-start').disabled=starting||running||!s.state||!!s.state?.dark||s.darkSetup||(s.editing?s.draft.length:s.state.pieces.length)===0;
      $('analysis-fixture-load').disabled=Boolean(s.state?.live||s.state?.jgs||s.state?.dark||s.darkSetup);
      $('analysis-stop').disabled=!running||starting;
      $('analysis-export').disabled=!result;$('analysis-copy').disabled=!result;
      $('analysis-status').textContent=statusNames[result?.status]||'尚未分析';
      $('analysis-status').dataset.status=result?.status||'idle';
      $('analysis-replay-auto').hidden=!replayAvailable(s);
      configuredContacts.disabled=practice;
      $('analysis-commander-policy-field').hidden=practice||!configuredContacts.checked;
      commanderPolicy.disabled=practice||!configuredContacts.checked;
      const liveOrder=$('analysis-live-order');
      liveOrder.hidden=!practice&&!standard&&!atLiveHead(s);
      if(practice){
        liveOrder.textContent='沿用本机练习的行动顺序。';
      }else if(standard){
        liveOrder.textContent='从所选行动方开始，按东 → 北 → 西 → 南轮转。';
      }else if(!liveOrder.hidden){
        try{
          const {order,source}=automaticOrder(orderValues(),{kind:'live',seat:s.seat,turnOrder:s.state.live.turn_order});
          liveOrder.textContent=`${source==='feed'?'棋谱源发布顺序':'已选循环顺序'}：${order.map(id=>seatName(s.state.seats,id)).join(' → ')}`;
        }catch{liveOrder.textContent='请选择循环顺序，或使用发布了顺序的棋谱源。';}
      }
      const stats=result?.stats||{};
      $('analysis-depth-done').textContent=numeric(result?.completed_depth)?`${result.completed_depth} 层`:'—';
      $('analysis-depth-working').textContent=numeric(result?.working_depth)?`${result.working_depth} 层`:'—';
      $('analysis-nodes').textContent=value(stats.search_nodes);
      $('analysis-elapsed').textContent=formatElapsed(result?.elapsed_ms);
      $('analysis-extra-stats').textContent=result?`叶评估 ${value(stats.leaf_evaluations)} · 生成走法 ${value(stats.generated_moves)} · 剪枝 ${value(stats.cutoffs)}\n领域推进 ${value(stats.domain_transitions)} · 特征走法计算 ${value(stats.feature_movegen_calls)} · 阻塞 ${value(stats.blocked_branches)}`:'等待 Rust 返回真实计数。';
      const coverage=result?.coverage;
      $('analysis-coverage').textContent=coverage?`根候选 ${value(coverage.root_total)} · 完成评分 ${value(coverage.root_evaluated)} · 阻塞 ${value(coverage.root_blocked)}${coverage.root_blocked>0?'；仅可核算子集，非全局前三。':''}`:'同一完整深度完成后，才显示可比较的候选。';
      $('analysis-baseline').textContent=result?.baseline?`当前基准 ${signed(result.baseline.total)}。候选分数评估推演末尾的团队局面。`:'';
      $('analysis-stop-reason').textContent=result?.stop_reason?`停止原因：${typeof result.stop_reason==='string'?result.stop_reason:JSON.stringify(result.stop_reason)}`:'';
      drawReplay(s);
      drawVerdicts();
      const candidates=result?.completed_depth>0?(result.candidates||[]).slice(0,3):[];
      const seats=s.state?.seats;
      const previewAllowed=canPreview(result);
      const present=(candidate,index,quickPreview=false)=>{
        const piece=s.state?.pieces.find(piece=>piece.node===candidate.action.from)?.piece;
        return candidateHtml(candidate,index,coord,seats,result?.evaluation_version,previewAllowed,{movingPiece:piece,quickPreview});
      };
      const bestMarkup=candidates.length
        ?`<h3>${bestMoveLabel(result)} <small>第 ${result.completed_depth} 层</small></h3>${present(candidates[0],0,true)}`
        :`<p class="analysis-empty">${running?'正在计算首个完整深度。':'尚无可推荐走法。'}</p>`;
      const alternatives=candidates.slice(1);
      const nextMarkup=alternatives.length
        ?`<h3>备选变招</h3>${alternatives.map((candidate,index)=>present(candidate,index+1,true)).join('')}`:'';
      $('analysis-alternatives').hidden=!alternatives.length;
      const other=displayedCandidates(result).slice(candidates.length);
      $('analysis-other-details').hidden=other.length===0;
      $('analysis-other-count').textContent=String(other.length);
      const nextOther=other.map((candidate,index)=>present(candidate,index+candidates.length)).join('');
      renderCandidateGroups({
        'analysis-best':bestMarkup,'analysis-alternatives':nextMarkup,'analysis-other-candidates':nextOther
      });
      $('analysis-blocked').innerHTML=(result?.blocked||[]).map(b=>`<li><strong>${esc(ruleLabels[b.field]||b.field||'规则边界')}</strong>${b.action?` · ${esc(coord(b.action.from))} → ${esc(coord(b.action.to))}`:''}<br>${esc(readableError(b.message||'该分支未评分，未假设战果。'))}<br><small>规则字段：${esc(b.field||'unknown')}</small></li>`).join('');
      $('analysis-blocked-details').hidden=!(result?.blocked?.length);
      highlight();
    }
    function cancelPolling(){if(pollTimer!==null){clearTimeout(pollTimer);pollTimer=null;}}
    async function poll(serial){
      if(serial!==generation)return;
      try{
        const next=unwrap(await bridge.request('/api/analysis'));
        if(serial!==generation)return;
        if(next&&(!result||next.id===result.id))acceptResult(next);
        draw();
        if(result?.status==='running')pollTimer=setTimeout(()=>poll(serial),120);
      }catch(error){if(serial===generation){say(`读取分析状态失败：${error.message}`,true);pollTimer=setTimeout(()=>poll(serial),500);}}
    }
    function invalidate(message){
      const oldResult=result;
      generation++;cancelPolling();selected=-1;clearHighlight();resetPreview();
      if(oldResult?.status==='running')pendingStop=pendingStop.then(()=>bridge.command(stopCommand(oldResult))).catch(error=>say(`停止旧分析失败：${error.message}`,true));
      result=null;
      if(message)say(message);
      draw();
    }
    async function start(automatic=null){
      if(starting||result?.status==='running'||snapshot().state?.dark||snapshot().darkSetup)return;
      starting=true;draw();
      try{
        const s=snapshot(),rootSeat=s.seat;
        const settings=searchSettings(s),standard=settings.rules_profile==='standard';
        const options={op:'analysis_start',root_seat:rootSeat,...settings};
        if(!standard)options.order=automatic?.order??(atLiveHead(s)
          ?automaticOrder(orderValues(),{kind:'live',seat:rootSeat,turnOrder:s.state.live.turn_order}).order
          :s.state?.computer?orderFromSeat(orderValues(),rootSeat):readOrder(orderValues(),rootSeat));
        const fixtureDetails=document.querySelector('.analysis-fixtures');if(fixtureDetails)fixtureDetails.open=false;
        await pendingStop;await bridge.ensureSession();await pendingStop;
        const current=snapshot();
        if(automatic&&automatic.target.key!==automaticTarget(current)?.key)return;
        if(current.seat!==rootSeat)throw Error('行动方已变化，请按当前局面开始分析。');
        const target=automaticTarget(current);
        if(target?.seat===rootSeat)lastAutoKey=target.key;
        const serial=++generation;cancelPolling();selected=-1;clearHighlight();resetPreview();
        if(automatic)options.reuse=true;
        const response=await bridge.command(options);
        const next=unwrap(response);
        if(serial!==generation){await bridge.command(stopCommand(next));return;}
        acceptResult(next);
        const limit=standard?`${settings.time_ms/1000} 秒`:`${settings.node_budget.toLocaleString('zh-CN')} 节点`;
        say(response.reused||next?.cached?'已恢复此局面和设置的分析结果。'
          :`目标 ${settings.max_depth} 层 · 预算 ${limit}。以实际完成深度为准。`);
        draw();if(result?.status==='running')pollTimer=setTimeout(()=>poll(serial),0);
      }catch(error){say(readableError(error.message),true);}finally{starting=false;draw();scheduleAutomaticAnalysis();}
    }
    async function stop(){
      if(result?.status!=='running')return;
      const serial=generation;
      try{
        const next=unwrap(await bridge.command(stopCommand(result)));
        if(serial!==generation)return;
        if(next)acceptResult(next);
        say('已请求停止；只保留最近完成深度的候选。');draw();
        cancelPolling();pollTimer=setTimeout(()=>poll(serial),0);
      }catch(error){say(error.message,true);}
    }
    function json(){return JSON.stringify({format:'junqi-open-analysis',schema_version:1,analysis:result},null,2)+'\n';}
    $('analysis-start').onclick=()=>start();$('analysis-stop').onclick=stop;
    for(const toggle of [auto,replayAuto])toggle?.addEventListener('change',()=>{
      lastAutoKey=null;
      scheduleAutomaticAnalysis();
    });
    $('analysis-replay-seat').onclick=()=>{
      const comparison=replayComparison(snapshot(),result);
      if(comparison?.status!=='other_seat')return;
      if(standardSearch(snapshot())){
        if(bridge.selectSeat?.(comparison.move.seat))say('已切到棋谱行动方，按标准规则自动轮转。');
        return;
      }
      let order;
      try{order=orderFromSeat(orderValues(),comparison.move.seat);}catch{order=null;}
      if(!bridge.selectSeat?.(comparison.move.seat))return;
      if(order){
        showOrder(order);
        say('已切到棋谱行动方，沿用你已选的循环顺序。');
      }else{
        say('已切到棋谱行动方，请明确选择四方分析顺序。');
      }
    };
    $('analysis-replay-route').onclick=()=>{
      const comparison=replayComparison(snapshot(),result);
      if(comparison?.status!=='scored')return;
      selected=comparison.index;highlight(true);
    };
    function chooseCandidate(event){
      const previewButton=event.target.closest('[data-analysis-preview]');
      if(previewButton)return openPreview(Number(previewButton.dataset.analysisPreview));
      const button=event.target.closest('[data-analysis-candidate]');
      if(!button)return;
      selected=Number(button.dataset.analysisCandidate);
      highlight(true);
    }
    for(const id of ['analysis-candidates','analysis-other-candidates'])$(id).onclick=chooseCandidate;
    $('analysis-export').onclick=()=>{
      if(!result)return;
      const url=URL.createObjectURL(new Blob([json()],{type:'application/json'})),link=document.createElement('a');
      link.href=url;link.download='VPlay-全明分析记录.json';link.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
      say('已导出独立分析 JSON；原棋局文件没有被改写。');
    };
    $('analysis-copy').onclick=async()=>{if(!result)return;try{await navigator.clipboard.writeText(json());say('已复制独立分析 JSON。');}catch{say('当前无法复制，请使用“导出分析”。',true);}};
    function fixture(){return fixtures.find(f=>f.id===$('analysis-fixture').value);}
    function showFixture(){const f=fixture();$('analysis-fixture-hint').textContent=f?`${f.name}。${f.expected?.rationale||f.source||''}`:'内置局面全部为人工已知身份，不来自 JGS。';}
    $('analysis-fixture').onchange=showFixture;
    $('analysis-fixture-load').onclick=async()=>{
      try{
        const f=fixture();
        if(!f)throw Error('请先选择固定测试局面。');
        await pendingStop;
        if(await bridge.loadFixture(f)===false)return;
        fixtureDocument=snapshot().replayDocument;
        parametersChanged();
        say(`已载入 ${f.id}；请明确选择四方分析顺序，再开始分析。`);
      }catch(error){say(error.message,true);}
    };
    $('analysis-fixture-order').onclick=()=>{
      const f=fixture();if(!f){say('请先选择固定测试局面。',true);return;}
      try{
        const order=readOrder(f.analysis_order,snapshot().seat);
        order.forEach((seat,index)=>{$(`analysis-order-${index}`).value=String(seat);});
        $('analysis-depth').value=String(f.max_depth);$('analysis-budget').value=String(f.node_budget);
        fixtureDocument=snapshot().replayDocument;
        const fixtureDetails=document.querySelector('.analysis-fixtures');if(fixtureDetails)fixtureDetails.open=false;
        parametersChanged();
        const seats=snapshot().state?.seats;
        say(`你已明确采用 ${f.id} 的人工分析顺序：${order.map(id=>seatName(seats,id)).join(' → ')}。`);
      }catch(error){say(error.message+' 请先载入题目或在左侧选择对应行动方。',true);}
    };
    function parametersChanged(){
      invalidate('分析参数已变化，旧建议已清除。');
      lastAutoKey=null;
      scheduleAutomaticAnalysis();
    }
    for(const id of ['analysis-order-0','analysis-order-1','analysis-order-2','analysis-order-3','analysis-depth','analysis-budget','analysis-standard-rules','analysis-configured-contacts','analysis-commander-policy']){
      $(id).addEventListener('change',parametersChanged);
    }
    $('analysis-deep-preset').onclick=()=>{
      $('analysis-depth').value=String(MAX_DEPTH);
      $('analysis-budget').value=String(MAX_BUDGET);
      parametersChanged();
      const limit=standardSearch(snapshot())?`${STANDARD_TIME_MS/1000} 秒`:'500 万节点';
      say(`已设置 10 层、${limit}，结果以实际完成深度为准。`);
    };
    function onRender(){
      const next=signature(snapshot());
      if(fingerprint!==null&&next!==fingerprint)invalidate('局面、行动方或实验配置已变化，旧分析与线路已失效。');
      fingerprint=next;
      if(!initialized&&snapshot().state){
        initialized=true;
        const seats=snapshot().state.seats;
        const options=(seats??fallbackSeats).map(({id})=>`<option value="${id}">${esc(seatName(seats,id))}</option>`).join('');
        for(let i=0;i<4;i++)$(`analysis-order-${i}`).innerHTML='<option value="">—</option>'+options;
        bridge.request('/api/analysis/fixtures').then(data=>{
          fixtures=[...(data.fixtures||[]),...(data.deep_example?[data.deep_example]:[])];
          $('analysis-fixture').innerHTML='<option value="">选择固定测试局面</option>'+fixtures.map(f=>`<option value="${esc(f.id)}">${esc(f.id)} · ${esc(f.name)}</option>`).join('');
          if(fixtures.some(f=>f.id==='F02'))$('analysis-fixture').value='F02';showFixture();
        }).catch(error=>{$('analysis-fixture-hint').textContent=`无法读取固定局面：${error.message}`;});
      }
      draw();
      scheduleAutomaticAnalysis();
    }
    window.addEventListener('vplay:render',onRender);
    fingerprint=signature(snapshot());onRender();
  }
  return {readOrder,orderFromSeat,formatElapsed,routeHighlightKeys,candidateHtml,displayedCandidates,replayComparison,automaticOrder,bestMoveLabel,verdictOf,mount};
});
