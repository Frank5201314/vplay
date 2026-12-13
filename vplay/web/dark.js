(function(root,factory){
  const api=factory();
  if(typeof module==='object')module.exports=api;
  else{
    const ready=()=>{root.VPlayDark=api.mount(root.VPlayBridge,root.PlayerBoard);};
    if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',ready,{once:true});
    else ready();
  }
})(globalThis,function(){
  'use strict';
  const beatableRanks=new Set(['军长','师长','旅长','团长','营长','连长','排长','工兵']);
  const markLabel=mark=>mark.kind==='beat'?`曾吃掉${mark.piece}并存活`:`标记为${mark.piece}`;
  const inferenceLabel=mark=>`战果或走法提示：${mark.pieces.join('、')}`;
  const itemAt=(entries,piece)=>entries?.find(item=>item.token_id===piece.token_id&&item.node===piece.node);
  const markable=(state,piece)=>piece&&piece.piece==null&&state.rules.seat_teams[piece.seat]!==state.rules.seat_teams[state.dark.perspective];
  const signed=value=>Number.isFinite(value)?`${value>0?'+':''}${Number(value.toFixed(1))}`:'—';
  const percent=value=>Number.isFinite(value)?new Intl.NumberFormat('zh-CN',{style:'percent',maximumFractionDigits:0}).format(value):'—';

  function annotate(pieces,dark){
    return pieces.map(piece=>{
      const mark=itemAt(dark.marks,piece),inferred=itemAt(dark.inferred,piece);
      if(mark)return {...piece,piece:mark.kind==='exact'?mark.piece:piece.piece,
        darkAnnotation:{kind:'mark',label:markLabel(mark)}};
      if(inferred?.pieces?.length)return {...piece,darkAnnotation:{kind:'inferred',label:inferenceLabel(inferred)}};
      return piece;
    });
  }

  function mount(bridge,boardUi){
    const $=id=>document.getElementById(id);
    const {esc,seatName,fallbackSeats}=boardUi;
    const markDialog=$('dark-mark-dialog'),battleDialog=$('dark-battle-dialog');
    let analyzing=false,report=null,reportKey=null,lastKey=null;
    let recordMode=false,source=null,pendingMark=null,pendingBattle=null,route=null;
    const snapshot=()=>bridge.getSnapshot();
    const state=()=>snapshot().state;
    const coord=id=>{const node=state()?.board.nodes.find(item=>item.id===id);return node?`(${node.x},${node.y})`:`节点${id}`;};
    const signature=()=>{
      const {state,editing}=snapshot();
      return !editing&&state?.dark?`${state.revision}:${state.cursor}:${state.dark.perspective}`:null;
    };
    const usable=()=>{const s=snapshot();return !s.editing&&!s.busy&&!s.state?.live;};
    function say(text,status='idle'){
      $('dark-status').textContent=text;
      $('dark-status').dataset.status=status;
    }
    function clearRoute(){
      const board=$('board');
      for(const element of board.querySelectorAll('.dark-source,.dark-target,.dark-route'))element.classList.remove('dark-source','dark-target','dark-route');
      for(const button of document.querySelectorAll('[data-dark-candidate]'))button.setAttribute('aria-pressed','false');
    }
    function updateRoute(){
      clearRoute();
      const board=$('board');
      const at=id=>board.querySelector(`[data-node-id="${id}"]`);
      if(recordMode&&source)at(source.node)?.classList.add('dark-source');
      if(!route)return;
      at(route.from)?.classList.add('dark-source');
      at(route.to)?.classList.add('dark-target');
      try{
        const keys=window.AnalysisPanel.routeHighlightKeys(route,state().drawing);
        for(const [edgeKind,edges] of Object.entries(keys)){
          for(const key of edges)board.querySelector(`[data-${edgeKind==='roads'?'road':'rail'}-edge="${key}"]`)?.classList.add('dark-route');
        }
      }catch(error){
        if(route.path)bridge.message(error.message,true);
      }
      document.querySelector(`[data-dark-candidate="${route.from}:${route.to}"]`)?.setAttribute('aria-pressed','true');
    }
    function clearCurrent(message,status='idle'){
      report=null;reportKey=null;route=null;
      $('dark-results').replaceChildren();
      $('dark-other-results').replaceChildren();
      $('dark-other').hidden=true;
      say(message,status);
    }
    function update(){
      const {state:s,editing,busy,darkSetup}=snapshot();
      if(!s)return;
      const dark=!editing&&s.dark;
      const controls=!editing&&s.has_session&&!s.live;
      $('analysis-mode').hidden=!controls;
      $('analysis-panel').hidden=Boolean(dark||darkSetup);
      $('dark-panel').hidden=!dark;
      $('view-open').setAttribute('aria-pressed',String(!dark));
      $('view-dark').setAttribute('aria-pressed',String(Boolean(dark)));
      $('view-open').disabled=busy||!dark||Boolean(dark.recording||s.computer);
      $('view-dark').disabled=busy||!!dark||Boolean(s.computer);
      if(s.jgs||s.computer||!dark)recordMode=false;
      const key=signature();
      if(lastKey!==key){
        clearCurrent(lastKey===null?'尚未分析':'局面或标记已更新，请重新分析。');
        source=null;pendingBattle=null;
        if(battleDialog.open)battleDialog.close();
        if(!dark){pendingMark=null;if(markDialog.open)markDialog.close();}
        lastKey=key;
      }
      if(!dark)return;
      $('dark-perspective').textContent=`${seatName(s.seats,dark.perspective)}视角`;
      $('dark-record').hidden=Boolean(s.jgs||s.computer);
      $('dark-record').disabled=busy||s.cursor<s.history.length;
      $('dark-record').setAttribute('aria-pressed',String(recordMode));
      $('dark-record').textContent=recordMode?'结束录入走子':'录入实战走子';
      $('dark-hint').textContent=s.computer?'点击本方棋子落子。未选本方棋子时，可点击敌方暗子补充标记。':recordMode?'先点实际走子的起点，再点终点。有吃子时选择你看到的战果。'
        :'点敌方暗子，标记确切身份或「曾吃掉师长并存活」。已记录的战果和走法也会限制暗子的身份。';
      $('dark-start').disabled=busy||analyzing||!s.pieces.some(piece=>piece.seat===dark.perspective);
      $('dark-reply').disabled=busy||analyzing;
      const reply=$('dark-reply'),previous=reply.value;
      const enemySeats=(s.seats??fallbackSeats).filter(item=>s.rules.seat_teams[item.id]!==s.rules.seat_teams[dark.perspective]&&!s.defeated?.[item.id]);
      const replyOptions=[new Option('只分析本手',''),
        ...enemySeats.map(({id})=>new Option(seatName(s.seats,id),String(id)))];
      if(enemySeats.length>1)replyOptions.push(new Option('任一对手的最强反击','all_enemies'));
      reply.replaceChildren(...replyOptions);
      if(replyOptions.some(option=>option.value===previous))reply.value=previous;
      const marks=dark.marks??[];
      $('dark-marks').hidden=!marks.length;
      $('dark-marks-summary').textContent=`本方标记（${marks.length}）`;
      $('dark-mark-list').innerHTML=marks.map(mark=>`<li><button class="text-button" type="button" data-dark-mark-node="${mark.node}">${esc(coord(mark.node))} · ${esc(markLabel(mark))}</button></li>`).join('');
      updateRoute();
    }
    async function changePerspective(id){
      const s=state();
      if(!usable()||s.computer||s.dark?.perspective===id||(s.dark?.recording&&id!==null))return;
      try{
        await bridge.updateDark({op:'dark_view',perspective:id},s.revision);
        bridge.message(id===null?'已切到明牌。':`已切到${seatName(s.seats,id)}四暗视角。`);
      }catch(error){bridge.message(error.message,true);}
    }
    function markOptions(preferred){
      const exact=$('dark-mark-kind').value==='exact';
      $('dark-mark-piece-label').textContent=exact?'棋子身份':'被吃掉的棋子';
      $('dark-mark-piece').replaceChildren(...state().catalog.filter(item=>exact||beatableRanks.has(item.piece))
        .map(item=>new Option(item.piece,item.piece)));
      if([...$('dark-mark-piece').options].some(option=>option.value===preferred))$('dark-mark-piece').value=preferred;
      $('dark-mark-help').textContent=exact?'只有你能确认这枚棋子的身份时才选此项。'
        :'例如对手吃掉你的师长并活下来，可选师长。这条标记从当前手数开始生效。';
    }
    function showMark(piece){
      const s=state(),mark=itemAt(s.dark.marks,piece),inferred=itemAt(s.dark.inferred,piece);
      pendingMark={node:piece.node,token_id:piece.token_id,revision:s.revision};
      $('dark-mark-context').textContent=`${seatName(s.seats,piece.seat)} ${coord(piece.node)}`;
      $('dark-mark-inference').hidden=!inferred?.pieces?.length;
      $('dark-mark-inference').textContent=inferred?.pieces?.length?inferenceLabel(inferred):'';
      $('dark-mark-kind').value=mark?.kind??'beat';
      markOptions(mark?.piece??'师长');
      $('dark-mark-clear').disabled=!mark;
      $('dark-mark-error').hidden=true;
      if(!markDialog.open)markDialog.showModal();
    }
    async function submitMark(mark){
      if(!pendingMark||!usable())return;
      const {node,token_id,revision}=pendingMark;
      try{
        await bridge.updateDark({op:'dark_mark',node,token_id,mark},revision);
        markDialog.close();
        bridge.message(mark?`已标记 ${coord(node)}：${markLabel(mark)}。重算时会应用这条信息。`:'已清除这枚棋子的手动标记。');
      }catch(error){
        $('dark-mark-error').textContent=error.message;
        $('dark-mark-error').hidden=false;
      }
    }
    async function submitBattle(move,battle){
      if(!usable())return;
      try{
        await bridge.updateDark({op:'dark_record',seat:move.seat,from:move.from,to:move.to,battle},move.revision);
        if(battleDialog.open)battleDialog.close();
        bridge.message(`已记录 ${seatName(state().seats,move.seat)} ${coord(move.from)} → ${coord(move.to)}。`);
      }catch(error){
        if(battleDialog.open){
          $('dark-battle-error').textContent=error.message;
          $('dark-battle-error').hidden=false;
        }else bridge.message(error.message,true);
      }
    }
    function selectNode(node){
      const s=state();
      if(!usable()||!s.dark)return;
      const piece=s.pieces.find(item=>item.node===node);
      if(recordMode&&!s.jgs){
        if(s.cursor!==s.history.length){bridge.message('请先跳至最新一步，再录入走子。',true);return;}
        if(!source){
          if(!piece){bridge.message('请先点实际走子的棋子。',true);return;}
          source=piece;route=null;updateRoute();
          bridge.message(`已选 ${seatName(s.seats,piece.seat)} ${coord(node)}，请点实际终点。`);
          return;
        }
        if(source.node===node){source=null;updateRoute();bridge.message('已取消选择起点。');return;}
        if(piece&&s.rules.seat_teams[piece.seat]===s.rules.seat_teams[source.seat]){
          bridge.message('请选择空位或被攻击的对手棋子。',true);return;
        }
        const move={seat:source.seat,from:source.node,to:node,revision:s.revision};
        if(!piece){submitBattle(move,null);return;}
        pendingBattle=move;
        $('dark-battle-context').textContent=`${seatName(s.seats,source.seat)} ${coord(source.node)} → ${seatName(s.seats,piece.seat)} ${coord(node)}`;
        $('dark-battle-error').hidden=true;
        battleDialog.showModal();
        return;
      }
      if(markable(s,piece))showMark(piece);
      else if(piece)bridge.message('请选择一枚敌方暗子进行标记。');
    }
    function candidateHtml(candidate,index){
      const {action,mean_gain,mean_after_reply,worst_gain,loss_fraction,mover_lost_fraction,scored_fraction,common_reply}=candidate;
      const reply=(report.reply_seat!=null||report.reply_scope==='all_enemies')?` · 反击后 ${signed(mean_after_reply)}`:'';
      const coverage=scored_fraction<1?` · 可评分样本 ${percent(scored_fraction)}`:'';
      const metrics=scored_fraction===0?'触及未决规则，样本无法评分。':
        `本手均值 ${signed(mean_gain)}${reply} · 最差 ${signed(worst_gain)}<br>走子阵亡 ${percent(mover_lost_fraction)} · 净亏子力 ${percent(loss_fraction)}${coverage}`;
      const rank=index===0&&candidate.score!=null?'首选':String(index+1);
      const counter=common_reply?`<small>常见反击 ${esc(seatName(state().seats,common_reply.seat))} ${esc(coord(common_reply.from))} → ${esc(coord(common_reply.to))} · ${percent(common_reply.sample_fraction)} 样本</small>`:'';
      return `<article class="dark-candidate"><button type="button" data-dark-candidate="${action.from}:${action.to}" aria-pressed="false"><span>${rank} · ${esc(coord(action.from))} → ${esc(coord(action.to))}</span><strong title="保守排序分">${signed(candidate.score)}</strong></button><small>${metrics}</small>${counter}</article>`;
    }
    async function analyze(){
      const s=state(),key=signature();
      if(!usable()||!s.dark||analyzing)return;
      const selectedReply=$('dark-reply').value;
      const replyParameters=selectedReply==='all_enemies'?{reply_scope:'all_enemies'}:
        selectedReply!==''?{reply_seat:Number(selectedReply)}:{};
      analyzing=true;clearCurrent('正在按当前已知信息计算候选…','running');update();
      const stillCurrent=()=>key===signature()&&selectedReply===$('dark-reply').value;
      try{
        const {dark_analysis:next}=await bridge.command({op:'dark_analyze',root_seat:s.dark.perspective,
          ...replyParameters});
        if(!stillCurrent())return;
        if(!Array.isArray(next?.candidates))throw Error('四暗分析返回格式无效。');
        report=next;reportKey=key;
        const candidates=next.candidates;
        $('dark-results').innerHTML=candidates.slice(0,3).map(candidateHtml).join('');
        $('dark-other-results').innerHTML=candidates.slice(3).map((candidate,index)=>candidateHtml(candidate,index+3)).join('');
        $('dark-other').hidden=candidates.length<=3;
        $('dark-other-summary').textContent=`其他候选（${Math.max(0,candidates.length-3)}）`;
        const samples=typeof next.samples_evaluated==='number'?` · ${next.samples_evaluated} 个身份样本`:'';
        const partial=next.partial_snapshot?' 当前按已摆棋子建模。':'';
        const combined=next.reply_scope==='all_enemies'?' 每个样本考虑任一对手的一次最强反击。':'';
        say(candidates.length?`完成 ${candidates.length} 个候选${samples}。风险比例来自本次样本。${partial}${combined}`:'当前没有可分析的走法。','done');
      }catch(error){if(stillCurrent())say(error.message,'error');}
      finally{analyzing=false;update();}
    }
    function showCandidate(event){
      const button=event.target.closest('[data-dark-candidate]');
      if(!button||reportKey!==signature())return;
      const candidate=report?.candidates.find(({action})=>`${action.from}:${action.to}`===button.dataset.darkCandidate);
      if(!candidate)return;
      route=candidate.action;source=null;updateRoute();
    }
    $('view-open').onclick=()=>changePerspective(null);
    $('view-dark').onclick=()=>changePerspective(snapshot().seat);
    $('dark-record').onclick=()=>{
      recordMode=!recordMode;source=null;route=null;update();
      bridge.message(recordMode?'请选择实战棋子的起点和终点。':'已退出走子录入，可以点击敌方暗子标记。');
    };
    $('dark-mark-list').onclick=event=>{
      const item=event.target.closest('[data-dark-mark-node]');
      if(item)selectNode(Number(item.dataset.darkMarkNode));
    };
    $('dark-mark-close').onclick=()=>markDialog.close();
    markDialog.onclose=()=>{pendingMark=null;};
    $('dark-mark-kind').onchange=()=>markOptions($('dark-mark-piece').value);
    $('dark-mark-form').onsubmit=event=>{
      event.preventDefault();
      submitMark({kind:$('dark-mark-kind').value,piece:$('dark-mark-piece').value});
    };
    $('dark-mark-clear').onclick=()=>submitMark(null);
    $('dark-battle-close').onclick=()=>battleDialog.close();
    battleDialog.onclose=()=>{pendingBattle=null;};
    battleDialog.onclick=event=>{
      const button=event.target.closest('[data-dark-battle]');
      if(button&&pendingBattle)submitBattle(pendingBattle,button.dataset.darkBattle);
    };
    $('dark-reply').onchange=()=>{clearCurrent('反击范围已变化，请重新分析。');updateRoute();};
    $('dark-start').onclick=analyze;
    $('dark-results').onclick=$('dark-other-results').onclick=showCandidate;
    window.addEventListener('vplay:render',update);
    update();
    return {annotate,changePerspective,selectNode};
  }
  return {annotate,markLabel,mount};
});
