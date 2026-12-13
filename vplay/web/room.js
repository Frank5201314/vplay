(() => {
  'use strict';
  const remote = document.body.dataset.vplayRoom === 'remote';
  const playerBoard = window.PlayerBoard;
  const localToken = document.querySelector('meta[name=vplay-token]')?.content;
  if (!remote && !localToken) return;
  const shell = document.createElement(remote ? 'section' : 'dialog');
  shell.className = 'net-room-shell';
  shell.id = 'net-room-shell';
  shell.setAttribute('aria-labelledby', 'net-room-title');
  shell.innerHTML = [
    '<header class="net-room-heading"><h2 id="net-room-title">联机房间 · 明牌练习</h2><div class="net-room-inline"><button id="net-room-stop" type="button" hidden>关闭房间</button><button id="net-room-hide" type="button">返回本机</button></div></header>',
    '<div class="net-room-content"><p id="net-room-alert" class="net-room-alert" role="status"></p>',
    '<div class="net-room-entry" id="net-room-entry"><form id="net-room-create">',
    '<strong>创建新局</strong>',
    '<label>联机人数<select id="net-room-players"><option value="2">2 人，各控制一队</option><option value="4">4 人，各控制一方</option></select></label>',
    '<label>监听地址<input id="net-room-listen" inputmode="decimal" placeholder="留空自动选择本机地址"></label>',
    '<label class="net-room-consent"><input id="net-room-accept" type="checkbox" required> 采用 V-Play 明牌练习规则</label>',
    '<button type="submit" class="primary">创建房间并开局</button></form>',
    '<form id="net-room-join"><strong>加入房间</strong>',
    '<label>房间邀请链接<input id="net-room-link" type="text" required placeholder="粘贴房主分配给你的完整链接" autocomplete="off"></label>',
    '<button type="submit">加入房间</button></form></div>',
    '<section class="net-room-invites" id="net-room-invites" hidden><h3>分配邀请链接</h3><div id="net-invite-links"></div><p id="net-room-loopback" class="muted" hidden>当前地址仅限本机。跨设备使用时，请以本机的局域网或组网 IP 创建房间。</p></section>',
    '<section id="net-room-game" class="net-room-layout" hidden>',
    '<div id="net-room-board" class="net-room-board" aria-label="联机棋盘"></div>',
    '<aside class="net-room-info"><strong id="net-room-turn"></strong><p id="net-room-seats" class="muted"></p>',
    '<output id="net-room-evaluation" class="net-room-evaluation" aria-label="形势分"></output>',
    '<div class="net-room-inline"><button id="net-room-leave" type="button">离开</button>',
    '<button id="net-room-save" type="button">导出棋谱</button></div><h3>悔棋与复盘</h3>',
    '<p id="net-room-history" class="net-room-clock"></p><input id="net-room-cursor" type="range" min="0" max="0" value="0" aria-label="房间复盘手数">',
    '<div class="net-room-inline"><button id="net-room-forward" type="button">回到最新</button>',
    '<button id="net-room-undo" type="button">请求悔一手</button><button id="net-room-yes" type="button" hidden>同意</button><button id="net-room-no" type="button" hidden>拒绝</button></div>',
    '<p class="muted" id="net-room-vote"></p><h3>变招分析</h3>',
    '<div class="net-room-inline"><label>目标深度<select id="net-room-depth"><option>1</option><option>2</option><option selected>3</option><option>4</option><option>6</option><option>8</option><option>10</option></select></label>',
    '<button type="button" id="net-room-analyze">分析当前局面</button><button type="button" id="net-room-cancel" hidden>停止</button></div>',
    '<label class="net-room-consent"><input id="net-room-auto" type="checkbox"> 轮到我时自动分析</label>',
    '<output id="net-room-analysis"></output><ol id="net-room-candidates" class="net-room-candidates"></ol>',
    '<div class="net-room-inline" id="net-room-variations" hidden><button id="net-room-prev-pv" type="button">上一步</button><output id="net-room-frame"></output><button id="net-room-next-pv" type="button">下一步</button><button id="net-room-exit-pv" type="button">退出预览</button></div>',
    '</aside></section></div>',
  ].join('');
  document.body.append(shell);
  if (!remote) {
    const button = document.createElement('button');
    button.type = 'button';
    button.id = 'net-room-open';
    button.className = 'wide';
    button.textContent = '联机房间';
    const anchor = document.getElementById('live-panel');
    if (anchor) anchor.before(button);
    else document.body.prepend(button);
    const style = document.createElement('link');
    style.rel = 'stylesheet';
    style.href = '/room.css';
    document.head.append(style);
    button.onclick = () => {
      shell.showModal();
      if (connection) schedule();
      else action(async () => {
        const existing = await desktop({op:'host_state'});
        if (existing) await enterHostedRoom(existing);
        else setNote('创建或加入可直接对弈的局域网房间。');
      });
    };
  }
  const get = id => shell.querySelector('#net-' + id);
  get('room-hide').hidden = remote;
  get('room-create').hidden = remote;
  let connection = null, hosted = null, geometry = null, latest = null, selected = null, preview = null;
  let report = null, timer = null, busy = false, generation = 0, failedSync = false, lastAutoRevision = null;
  const esc = playerBoard.esc;
  const name = seat => playerBoard.seatName(geometry?.seats, seat);
  const setNote = (message, error = false) => {
    get('room-alert').textContent = message;
    get('room-alert').dataset.error = String(error);
  };
  function inviteLink(text) {
    let url;
    try { url = new URL(text.trim()); }
    catch { throw Error('请粘贴完整的 V-Play 房间邀请链接。'); }
    if (url.protocol !== 'http:' || !/^\d{1,3}(\.\d{1,3}){3}$/.test(url.hostname) ||
        !url.port || url.pathname !== '/' || url.search || url.username || url.password ||
        !/^#[0-9a-f]{48}$/i.test(url.hash)) {
      throw Error('邀请链接须包含房主的 IPv4 地址、端口和完整凭证。');
    }
    return {address:url.origin,key:url.hash.slice(1)};
  }
  async function api(path, command, headers) {
    const response = await fetch(path, {
      method: 'POST', headers: {'Content-Type':'application/json',...headers},
      body: JSON.stringify(command), credentials: 'omit', cache:'no-store', redirect:'error',
    });
    const answer = await response.json().catch(() => ({}));
    if (!response.ok) throw Error(answer.error || '无法完成房间操作。');
    return answer;
  }
  function desktop(command) {
    return api('/api/lan-room', command, {'X-VPlay-Token':localToken});
  }
  async function request(client, op, body = {}) {
    const command = {room_protocol:1,op,...body};
    if (!remote) return desktop({op:'relay',...client,command});
    if (client.address !== location.origin) throw Error('请在对应房间地址打开该邀请链接。');
    return (await api('/api/room',command,{'X-VPlay-Room-Key':client.key})).result;
  }
  async function desktopGeometry() {
    const response = await fetch('/api/state',{headers:{'X-VPlay-Token':localToken},cache:'no-store'});
    if (!response.ok) throw Error('无法读取本机棋盘。');
    const {layout,drawing,seats} = await response.json();
    return {layout,drawing,seats};
  }
  function parts(pieces) {
    if (!Array.isArray(pieces)) throw Error('房间棋盘数据无效。');
    return pieces.map(({node,seat,piece}) => {
      if (!Number.isSafeInteger(node) || !Number.isInteger(seat) || seat < 0 || seat > 3 || typeof piece !== 'string') {
        throw Error('房间棋子数据无效。');
      }
      return {node,seat,piece};
    });
  }
  function clearAnalysis() {
    report = null;
    preview = null;
    get('room-analysis').textContent = '';
    get('room-candidates').replaceChildren();
  }
  function apply(state) {
    if (state?.unchanged) return;
    if (!state || state.room_protocol !== 1 || !Number.isSafeInteger(state.revision)) {
      throw Error('房间没有返回可用棋盘。');
    }
    state.pieces = parts(state.pieces);
    if (!latest || latest.revision !== state.revision || latest.cursor !== state.cursor) {
      selected = null;
      clearAnalysis();
    }
    latest = state;
    render();
  }
  function renderInvites() {
    get('room-invites').hidden = !hosted;
    if (!hosted) return;
    const links = get('invite-links');
    links.replaceChildren();
    for (const entry of hosted.invites) {
      const label = document.createElement('label');
      label.textContent = entry.seats.map(name).join(' / ');
      const field = document.createElement('input');
      field.type = 'text';
      field.value = entry.link;
      field.readOnly = true;
      field.addEventListener('focus', () => field.select());
      label.append(field);
      links.append(label);
    }
    get('room-loopback').hidden = !(new URL(hosted.address)).hostname.startsWith('127.');
  }
  async function join(client) {
    if (remote && client.address !== location.origin) throw Error('请在房主地址打开该邀请。');
    const state = await request(client,'state',{layout:remote});
    geometry = remote ? {layout:state.layout,drawing:state.drawing,seats:state.seats} : await desktopGeometry();
    connection = client;
    latest = null;
    failedSync = false;
    lastAutoRevision = null;
    apply(state);
    renderInvites();
    setNote('已连接。轮到你时，点击棋子和高亮棋位走棋。');
  }
  async function enterHostedRoom(room) {
    hosted = room;
    renderInvites();
    await join(inviteLink(room.invites[0].link));
  }
  function resetConnection(message) {
    connection = null;
    latest = null;
    selected = null;
    failedSync = false;
    lastAutoRevision = null;
    clearAnalysis();
    renderInvites();
    setNote(message);
  }
  async function refresh(force = false) {
    if (!connection || !latest) return;
    const client = connection;
    const serial = generation;
    const cursor = latest.cursor < latest.latest ? latest.cursor : null;
    const args = {cursor, ...(!force ? {since_revision:latest.revision} : {})};
    let snapshot;
    try { snapshot = await request(client,'state',args); }
    catch (error) {
      if (cursor === null) throw error;
      snapshot = await request(client,'state');
    }
    if (serial !== generation || client !== connection) return;
    const recovering = failedSync;
    failedSync = false;
    apply(snapshot);
    if (recovering) {
      setNote('已恢复房间同步。');
      if (snapshot.unchanged) render();
    }
    if (report?.status === 'running') {
      const key = latest.revision + ':' + latest.cursor;
      const result = await request(client,'analysis',{cursor:latest.cursor});
      if (serial !== generation || client !== connection || !latest ||
          key !== latest.revision + ':' + latest.cursor) return;
      if (result.analysis) showAnalysis(result.analysis);
    }
  }
  function schedule() {
    clearTimeout(timer);
    if (!connection || (!remote && !shell.open)) return;
    timer = setTimeout(async () => {
      if (!busy) {
        try { await refresh(); maybeAnalyze(); }
        catch (error) {
          failedSync = true;
          setNote(error.message,true);
          render();
        }
      }
      schedule();
    },600);
  }
  async function action(task) {
    if (busy) return;
    busy = true;
    generation++;
    render();
    try { await task(); }
    catch (error) { setNote(error.message,true); }
    finally {
      busy = false;
      render();
      schedule();
    }
  }
  function render() {
    get('room-entry').hidden = Boolean(connection);
    get('room-game').hidden = !latest;
    get('room-stop').hidden = !hosted;
    get('room-stop').disabled = busy;
    if (!latest) return;
    const {latest:head,cursor,history,turn,undo,legal,seats_controlled:controlled} = latest;
    const canPlay = !busy && !failedSync && !preview && cursor === head && controlled.includes(turn.active_seat);
    const turnText = turn.finished
      ? (Number.isInteger(turn.winner_team) ? (geometry.seats.filter(s => s.team === turn.winner_team).map(s=>s.name).join(' / ')+'队胜') : '棋局已结束')
      : (controlled.includes(turn.active_seat) ? '轮到你 · ' : '等待 · ') + name(turn.active_seat);
    get('room-turn').textContent = turnText;
    get('room-seats').textContent = '你的座位 ' + controlled.map(name).join(' / ');
    const evaluation = latest.evaluation;
    const leader = geometry.seats.filter(seat => seat.team === evaluation?.leading_team)
      .map(seat => seat.name).join(' / ');
    get('room-evaluation').textContent = leader
      ? `${leader}队领先 ${Math.abs(evaluation.score).toLocaleString('zh-CN')} 分`
      : '均势 · 0 分';
    const timeline=get('room-cursor');
    timeline.max = String(head);
    timeline.value = String(cursor);
    timeline.disabled = busy || head === 0;
    get('room-history').textContent = '复盘进度 '+cursor+' / '+head;
    get('room-forward').disabled = busy || (cursor === head && !preview);
    get('room-undo').disabled = busy || !head || Boolean(undo);
    get('room-yes').hidden = !undo || undo.approved[latest.player];
    get('room-no').hidden = !undo;
    get('room-yes').disabled = busy;
    get('room-no').disabled = busy;
    get('room-vote').textContent = undo ? '悔棋待确认 '+undo.approved.filter(Boolean).length+' / '+undo.approved.length : '';
    get('room-analyze').disabled = busy || preview !== null || report?.status === 'running' || latest.analysis_seat == null;
    get('room-cancel').hidden = report?.status !== 'running';
    get('room-save').disabled = busy;
    const board = get('room-board');
    const frame = preview?.frames[preview.index];
    const targets = canPlay && selected !== null ? legal.filter(move=>move.from===selected).map(move=>move.to) : [];
    const last = frame?.action ?? (cursor ? history[cursor-1] : null);
    board.innerHTML = playerBoard.boardSvg(geometry.layout,geometry.drawing,frame?parts(frame.pieces):latest.pieces,canPlay?selected:null,targets,last,geometry.seats);
    get('room-variations').hidden = !preview;
    if (preview) {
      get('room-prev-pv').disabled = preview.index === 0;
      get('room-next-pv').disabled = preview.index + 1 === preview.frames.length;
      get('room-frame').textContent = preview.index+' / '+(preview.frames.length - 1);
    }
  }
  function showAnalysis(next) {
    report = next;
    const candidates = Array.isArray(next.candidates) ? next.candidates.slice(0,3) : [];
    const phase = next.status === 'running' ? '计算中' : '分析结果';
    const depth = Number(next.completed_depth || 0);
    const visits = Number(next.stats?.search_nodes || 0);
    get('room-analysis').textContent = phase+' · 完成 '+depth+' 层 · '+visits.toLocaleString('zh-CN')+' 节点'+
      (next.stop_reason && next.status !== 'running' ? '\n'+next.stop_reason : '');
    get('room-candidates').innerHTML = candidates.map((candidate,index) => {
      const {from,to}=candidate.action;
      return '<li><button type="button" data-net-candidate="'+index+'">'+(index===0?'首选':'变招 '+index)+
        ' · '+esc(from)+' → '+esc(to)+' · '+esc(candidate.score)+' 分</button></li>';
    }).join('');
    render();
  }
  get('room-hide').onclick = () => shell.close();
  shell.addEventListener('close', () => { clearTimeout(timer); });
  get('room-create').onsubmit = event => {
    event.preventDefault();
    action(async () => {
      const created = await desktop({op:'host', listen:get('room-listen').value, players:Number(get('room-players').value),
        accepted:get('room-accept').checked});
      await enterHostedRoom(created);
    });
  };
  get('room-join').onsubmit = event => {
    event.preventDefault();
    action(() => join(inviteLink(get('room-link').value)));
  };
  get('room-stop').onclick = () => action(async () => {
    await desktop({op:'close'});
    hosted = null;
    resetConnection('房间已关闭。');
  });
  get('room-leave').onclick = () => action(async () => {
    if (hosted) {
      await desktop({op:'close'});
      hosted = null;
    }
    resetConnection('已离开房间。');
  });
  get('room-cursor').onchange = () => {
    const cursor = Number(get('room-cursor').value);
    action(async () => apply(await request(connection,'state',{cursor})));
  };
  get('room-forward').onclick = () => action(async () => {
    preview = null;
    apply(await request(connection,'state'));
  });
  function vote(choice) {
    action(async () => apply(await request(connection,'undo_vote',{vote:choice,revision:latest.revision})));
  }
  get('room-undo').onclick = () => vote('request');
  get('room-yes').onclick = () => vote('agree');
  get('room-no').onclick = () => vote('deny');
  function chooseNode(event) {
    const node = event.target.closest('[data-node-id]');
    if (!node || !latest || busy || failedSync || preview || latest.cursor !== latest.latest ||
        !latest.seats_controlled.includes(latest.turn.active_seat)) return;
    const id = Number(node.dataset.nodeId);
    if (selected !== null && latest.legal.some(move => move.from === selected && move.to === id)) {
      const from = selected;
      action(async () => {
        try { apply(await request(connection,'play',{revision:latest.revision,from,to:id})); }
        catch (error) { await refresh(true); throw error; }
      });
    } else {
      selected = latest.legal.some(move => move.from === id) && selected !== id ? id : null;
      render();
    }
  }
  get('room-board').onclick = chooseNode;
  get('room-board').onkeydown = event => {
    if (event.key==='Enter'||event.key===' ') { event.preventDefault(); chooseNode(event); }
  };
  get('room-save').onclick = () => action(async () => {
    const save = await request(connection,'save');
    const file = URL.createObjectURL(new Blob([JSON.stringify(save,null,2)],{type:'application/json'}));
    const anchor = document.createElement('a');
    anchor.href = file;
    anchor.download = 'V-Play-联机棋谱.json';
    anchor.click();
    setTimeout(()=>URL.revokeObjectURL(file),1000);
  });
  function analyze() {
    return action(async () => {
      const {analysis} = await request(connection,'analysis_start',{
        revision:latest.revision,cursor:latest.cursor,depth:Number(get('room-depth').value)
      });
      showAnalysis(analysis);
    });
  }
  function maybeAnalyze() {
    if ((!remote && !shell.open) || !get('room-auto').checked || !latest || !connection || busy || failedSync || preview || report ||
        latest.undo || latest.cursor !== latest.latest || lastAutoRevision === latest.revision ||
        !latest.seats_controlled.includes(latest.turn.active_seat)) return;
    lastAutoRevision = latest.revision;
    analyze();
  }
  get('room-analyze').onclick = analyze;
  get('room-auto').onchange = maybeAnalyze;
  get('room-cancel').onclick = () => action(async () => {
    const {analysis} = await request(connection,'analysis_stop',{cursor:latest.cursor});
    if (analysis) showAnalysis(analysis);
  });
  get('room-candidates').onclick = event => {
    const button = event.target.closest('[data-net-candidate]');
    const candidate = button && report?.candidates?.[Number(button.dataset.netCandidate)];
    if (!candidate) return;
    action(async () => {
      const {id,completed_depth:depth} = report;
      const {from,to} = candidate.action;
      const variation = await request(connection,'analysis_preview',{cursor:latest.cursor,id,depth,from,to});
      if (!Array.isArray(variation.frames) || variation.frames.length < 2) throw Error('变招未完成，请稍后再试。');
      preview = {frames:variation.frames,index:0};
    });
  };
  get('room-prev-pv').onclick = () => { if(preview && preview.index>0) { preview.index--;render(); } };
  get('room-next-pv').onclick = () => { if(preview && preview.index+1<preview.frames.length) { preview.index++;render(); } };
  get('room-exit-pv').onclick = () => { preview = null;render(); };
  if (remote) {
    if (location.hash) action(() => join(inviteLink(location.href)));
    else setNote('请打开房主发给你的完整邀请链接。');
  }
})();
