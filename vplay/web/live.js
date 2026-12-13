(function(root,factory){
  const api=factory();
  if(typeof module==='object')module.exports=api;
  else{
    const ready=()=>api.mount(root.VPlayBridge);
    if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',ready,{once:true});
    else ready();
  }
})(globalThis,function(){
  'use strict';
  const maxBytes=3.5*1024*1024;
  const pollInterval=2000;
  const pollIntervals=[1000,pollInterval,5000];
  const requestTimeout=5000;
  const maxBackoff=30000;

  function sourceUrl(input){
    let url;
    try{url=new URL(input.trim());}
    catch{throw Error('请输入完整的棋谱源地址。');}
    const loopback=['localhost','127.0.0.1','[::1]'].includes(url.hostname);
    if(url.protocol!=='https:'&&!(url.protocol==='http:'&&loopback)){
      throw Error('棋谱源需要 HTTPS 或本机回环 HTTP 地址。');
    }
    if(url.username||url.password)throw Error('棋谱源地址不能包含用户名或密码。');
    url.hash='';
    return url.href;
  }

  function normalizeFeed(value){
    if(value?.format==='junqi-vplay'&&Array.isArray(value.actions)){
      return {kind:'save',feed:{format:'junqi-vplay-live',live_version:1,game_id:'public-replay',
        sequence:value.actions.length,active_seat:null,save:value}};
    }
    const seat=value?.active_seat;
    if(value?.format!=='junqi-vplay-live'||value.live_version!==1||
      typeof value.game_id!=='string'||!value.game_id.trim()||
      !Number.isSafeInteger(value.sequence)||value.sequence<0||
      (seat!==null&&(!Number.isInteger(seat)||seat<0||seat>3))||
      !value.save||typeof value.save!=='object'||Array.isArray(value.save)){
      throw Error('棋谱源没有提供支持的 V-Play 棋局或跟随数据。');
    }
    const {turn_order:order,...feed}=value;
    if(order!=null){
      if(!Array.isArray(order)||order.length!==4||new Set(order).size!==4||
        !order.every(seat=>Number.isInteger(seat)&&seat>=0&&seat<4)){
        throw Error('棋谱源的四方行动顺序须列出四个不同座位。');
      }
      const start=order.indexOf(0);
      feed.turn_order=[...order.slice(start),...order.slice(0,start)];
    }
    return {kind:'live',feed};
  }

  async function readFeed(url,signal,fetchImpl=fetch){
    let response;
    try{
      response=await fetchImpl(url,{method:'GET',mode:'cors',credentials:'omit',
        referrerPolicy:'no-referrer',redirect:'error',cache:'no-store',signal});
    }catch(error){
      if(signal.aborted)throw error;
      throw Error('无法读取棋谱源，请确认地址可访问并允许跨域读取。');
    }
    if(!response.ok){
      await response.body?.cancel();
      throw Error(`棋谱源返回 HTTP ${response.status}。`);
    }
    if(Number(response.headers.get('content-length'))>maxBytes){
      await response.body?.cancel();
      throw Error('棋谱源超过 3.5 MB 限制。');
    }
    if(!response.body)throw Error('棋谱源返回空响应。');
    const reader=response.body.getReader();
    const decoder=new TextDecoder('utf-8',{fatal:true});
    const text=[];
    let bytes=0;
    try{
      for(;;){
        const {value,done}=await reader.read();
        if(done)break;
        bytes+=value.byteLength;
        if(bytes>maxBytes)throw Error('棋谱源超过 3.5 MB 限制。');
        text.push(decode(decoder,value));
      }
      text.push(decode(decoder));
    }catch(error){
      void reader.cancel().catch(()=>{});
      throw error;
    }finally{reader.releaseLock();}
    let data;
    try{data=JSON.parse(text.join(''));}
    catch{throw Error('棋谱源没有返回有效的 JSON。');}
    return normalizeFeed(data);
  }
  function decode(decoder,value){
    try{return decoder.decode(value,{stream:value!==undefined});}
    catch{throw Error('棋谱源没有返回有效的 UTF-8 数据。');}
  }

  function createFollower({read=readFeed,apply,detach,current,notify}){
    let source=null,timer=null,flight=null,abort=null,stopping=false;
    function schedule(delay){
      clearTimeout(timer);
      timer=setTimeout(()=>{
        timer=null;
        const connection=source;
        flight=poll(connection).then(nextDelay=>{
          flight=null;
          if(source===connection)schedule(nextDelay);
        });
      },delay);
    }
    async function poll(connection){
      const controller=new AbortController();
      abort=controller;
      let timedOut=false;
      const timeout=setTimeout(()=>{timedOut=true;controller.abort();},requestTimeout);
      try{
        const {kind,feed}=await read(connection.url,controller.signal);
        clearTimeout(timeout);
        if(source!==connection)return;
        if(timedOut)throw Error('读取棋谱超时。');
        const last=current();
        if((connection.kind&&connection.kind!==kind)||(last&&last.game_id!==feed.game_id)){
          throw Error('来源已切换棋局或格式。请断开后重新连接。');
        }
        if(last&&feed.sequence<last.sequence)throw Error('棋谱源序号回退，保留最近已同步的局面。');
        const signature=JSON.stringify(feed);
        if(!last||feed.sequence>last.sequence||signature!==connection.signature)await apply(feed);
        if(source===connection){
          connection.kind=kind;
          connection.signature=signature;
          connection.failures=0;
          notify('synced','已同步 · 正在跟随');
        }
        return connection.interval;
      }catch(error){
        if(source!==connection)return;
        const delay=Math.min(requestTimeout*2**connection.failures,maxBackoff);
        connection.failures+=1;
        const reason=timedOut?'读取棋谱超时。':error.message;
        notify('stale',`同步中断。${reason} ${delay/1000} 秒后重试。`);
        return delay;
      }finally{
        clearTimeout(timeout);
        abort=null;
      }
    }
    function start(input,interval=pollInterval){
      if(source||stopping)return;
      const url=sourceUrl(input);
      if(!pollIntervals.includes(interval))throw Error('请选择有效的同步间隔。');
      source={url,interval,kind:null,signature:null,failures:0};
      notify('connecting','正在读取棋谱源…');
      schedule(0);
    }
    function retry(){
      if(!source||flight||stopping)return;
      notify('reconnecting','正在重试读取棋谱源…');
      schedule(0);
    }
    async function stop(){
      if(stopping)return;
      stopping=true;
      source=null;
      clearTimeout(timer);
      abort?.abort();
      notify('stopping','正在断开…');
      try{
        await flight;
        if(current())await detach();
      }finally{stopping=false;}
    }
    return {start,retry,stop,polling:()=>source!==null};
  }

  function mount(bridge){
    const $=id=>document.getElementById(id);
    if(!bridge||!$('live-panel'))return;
    let phase='idle',message='未连接',changingView=false,viewError='';
    const current=()=>bridge.getSnapshot().state?.live;
    const follower=createFollower({apply:bridge.applyLiveFeed,detach:bridge.stopLive,current,notify});
    function notify(next,text){phase=next;message=text;draw();}
    function draw(){
      const {state}=bridge.getSnapshot();
      const live=state?.live;
      const paused=live?.following_latest===false;
      const polling=follower.polling();
      const orphaned=!!live&&!polling&&phase==='idle';
      const status=$('live-status');
      status.dataset.status=orphaned?'stale':phase;
      status.dataset.view=paused?'paused':'latest';
      $('live-board-stale').hidden=!live||status.dataset.status!=='stale';
      const text=viewError||(orphaned
        ? '已保留最近的棋谱局面。重新输入原地址继续同步，或断开。'
        : paused&&phase==='synced'?'已暂停看盘 · 继续接收棋谱':message);
      if(status.textContent!==text)status.textContent=text;
      $('live-url').disabled=$('live-interval').disabled=polling||phase==='stopping';
      $('live-start').disabled=!state||polling||phase==='stopping';
      $('live-stop').disabled=(!polling&&!live)||phase==='stopping'||changingView;
      $('live-retry').hidden=phase!=='stale'||!polling;
      $('live-view-controls').hidden=!live;
      $('live-pause').hidden=paused;
      $('live-resume').hidden=!paused;
      $('live-pause').disabled=$('live-resume').disabled=changingView||phase==='stopping';
      $('live-auto-analysis').disabled=!live||paused||phase==='stopping';
      $('live-auto-label').textContent=paused?'新局面自动分析（已暂停）':'新局面自动分析';
      const hint=!live?'支持公开或自己发布的明牌棋谱。':paused?'仍会同步新着法，可在当前手手动分析。':
        live.active_seat==null?'来源未提供行动方。暂停看盘后可选择行动方来分析。':
        live.turn_order?'来源已提供行动顺序。也可在分析设置里自行指定。':
        '请在分析设置里明确选四方行动顺序，开启后自动分析新着法。';
      if($('live-analysis-hint').textContent!==hint)$('live-analysis-hint').textContent=hint;
      const meta=$('live-meta');
      meta.hidden=!live;
      if(live){
        const seat=live.active_seat==null?'行动方未提供':`${PlayerBoard.seatName(state.seats,live.active_seat)}行动`;
        meta.textContent=`${live.game_id} · 序号 ${live.sequence} · 当前第 ${state.cursor} 步 · 最新第 ${state.history.length} 步 · ${paused?'最新局面：':''}${seat}`;
      }else meta.textContent='';
      if(orphaned)$('live-panel').open=true;
    }
    $('live-form').addEventListener('submit',event=>{
      event.preventDefault();
      if(!bridge.getSnapshot().state)return;
      try{follower.start($('live-url').value,Number($('live-interval').value));}
      catch(error){notify('stale',error.message);}
    });
    async function changeView(latest,button){
      if(changingView)return;
      const retainFocus=document.activeElement===button;
      changingView=true;viewError='';draw();
      try{
        await bridge.setLiveFollowing(latest);
      }catch(error){viewError=error.message;}
      finally{
        changingView=false;draw();
        if(retainFocus)$(viewError?button.id:latest?'live-pause':'live-resume').focus({preventScroll:true});
      }
    }
    $('live-pause').onclick=event=>changeView(false,event.currentTarget);
    $('live-resume').onclick=event=>changeView(true,event.currentTarget);
    $('live-stop').onclick=async()=>{
      viewError='';
      try{
        await follower.stop();
        $('live-auto-analysis').checked=false;
        notify('idle','已断开，已返回本机工作区。');
      }catch(error){notify('stale',`断开失败。${error.message}`);}
    };
    $('live-retry').onclick=follower.retry;
    window.addEventListener('vplay:render',draw);
    draw();
  }
  return {sourceUrl,normalizeFeed,readFeed,createFollower,mount};
});
