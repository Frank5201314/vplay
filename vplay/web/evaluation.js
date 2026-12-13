(function (root, factory) {
  const api = factory();
  if (typeof module === 'object') module.exports = api;
  else api.mount(root);
})(globalThis, function () {
  'use strict';

  const meterLimit = 2000;
  const directions = ['东', '西', '南', '北'];
  const fields = [
    ['material', '子力'],
    ['rail_mobility', '铁路机动'],
    ['cooperation', '对家协同'],
    ['camps', '行营控制'],
    ['tactical_pressure', '战术压制'],
    ['center_control', '中央控制'],
    ['flag_safety', '军旗防护'],
  ];
  const points = new Intl.NumberFormat('zh-CN');
  const signed = value => value > 0 ? '+' + points.format(value) :
    value < 0 ? '−' + points.format(-value) : '0';

  function teamNames(state) {
    const assignments = state.rules.seat_teams;
    return [0, 1].map(team => {
      const names = assignments.flatMap((seatTeam, id) => seatTeam === team
        ? [state.seats?.find(seat => seat.id === id)?.name ?? '座位' + id]
        : []);
      const compass = names.map(name => /^([东西南北])方$/u.exec(name)?.[1]);
      if (names.length && compass.every(Boolean)) {
        return directions.filter(direction => compass.includes(direction)).join('') + '队';
      }
      return names.length ? names.join('与') + '队' : '队伍 ' + (team + 1);
    });
  }

  function rangeText([low, high], teams) {
    const boundary = value => value === 0 ? '均势' :
      teams[value > 0 ? 0 : 1] + '领先 ' + points.format(Math.abs(value)) + ' 分';
    if (low === high) return boundary(low);
    if (low > 0 || high < 0) {
      const team = low > 0 ? 0 : 1;
      const [smaller, larger] = team === 0 ? [low, high] : [-high, -low];
      return teams[team] + '领先 ' + points.format(smaller) + '–' + points.format(larger) + ' 分';
    }
    return boundary(low) + '至' + boundary(high);
  }

  function presentation(report, teams) {
    const {mode, score, samples, range, partial_snapshot: partial, breakdown = {}} = report;
    if (!['open', 'dark'].includes(mode) || !Number.isFinite(score)) {
      throw Error('形势评估缺少有效分数');
    }
    const dark = mode === 'dark';
    const team = score === 0 ? null : score > 0 ? 0 : 1;
    const result = team == null ? (dark ? '估计均势 · 0 分' : '均势 · 0 分')
      : teams[team] + (dark ? '估计领先 ' : '领先 ') + points.format(Math.abs(score)) + ' 分';
    const hasRange = dark && Array.isArray(range) && range.length === 2 &&
      range.every(Number.isFinite) && range[0] <= range[1];
    const notes = [dark ? '四暗估算' : '明牌评估'];
    if (dark && Number.isInteger(samples) && samples > 0) notes.push(samples + ' 个样本');
    if (hasRange && range[0] < 0 && range[1] > 0) notes.push('样本跨越均势');
    return {
      result,
      team,
      meter: Math.max(-meterLimit, Math.min(meterLimit, score)),
      note: notes.join(' · '),
      range: hasRange ? '样本分差范围：' + rangeText(range, teams) : '',
      scope: dark && partial ? '按手工摆入的棋子与已知观察估算。' : '',
      breakdown: fields.flatMap(([key, label]) => Number.isFinite(breakdown[key])
        ? [[label, signed(breakdown[key])]]
        : []),
    };
  }

  function createTracker({read, show}) {
    let active = null;
    return function update({state, editing}) {
      const mode = state?.dark ? 'dark' : 'open';
      const position = !editing && state?.has_session
        ? [state.revision, mode, state.dark?.perspective].join(':')
        : null;
      if (position === (active?.position ?? null)) return;
      active?.controller.abort();
      active = null;
      if (position === null) {
        show('hidden');
        return;
      }

      const pending = {position, controller: new AbortController()};
      active = pending;
      show('loading', null, state);
      Promise.resolve().then(() => {
        if (active === pending) return read(pending.controller.signal);
      }).then(payload => {
        if (active !== pending) return;
        if (payload?.revision !== state.revision || payload.evaluation?.mode !== mode) {
          show('stale', null, state);
        } else {
          show('ready', payload.evaluation, state);
        }
      }).catch(error => {
        if (active === pending) show('failed', error, state);
      });
    };
  }

  function mount(root) {
    const document = root.document;
    const byId = id => document.getElementById(id);
    const panel = byId('position-evaluation');
    const result = byId('position-result');
    const meter = byId('position-meter');
    const detail = byId('position-detail');
    const note = byId('position-note');
    const range = byId('position-range');
    const scope = byId('position-scope');
    const terms = byId('position-terms');

    function show(phase, value, state) {
      panel.hidden = phase === 'hidden';
      if (panel.hidden) return;
      panel.setAttribute('aria-busy', String(phase === 'loading'));
      panel.dataset.phase = phase;
      const names = teamNames(state);
      byId('position-team-0').textContent = names[0];
      byId('position-team-1').textContent = names[1];
      meter.setAttribute('aria-label', names[0] + '在左，' + names[1] + '在右');
      meter.dataset.team = '';
      meter.setAttribute('aria-hidden', String(phase !== 'ready'));
      meter.style.removeProperty('--score-reach');
      detail.hidden = true;

      if (phase !== 'ready') {
        const status = phase === 'loading' ? '正在计算' : phase === 'stale' ? '等待局面同步' : '暂时无法评分';
        result.textContent = status;
        meter.removeAttribute('aria-valuenow');
        meter.setAttribute('aria-valuetext', status);
        note.textContent = phase === 'failed' ? value.message : '';
        return;
      }

      const view = presentation(value, names);
      result.textContent = view.result;
      meter.dataset.team = view.team ?? '';
      meter.style.setProperty('--score-reach', (Math.abs(view.meter) / meterLimit * 50) + '%');
      meter.setAttribute('aria-valuenow', view.meter);
      meter.setAttribute('aria-valuetext', view.result);
      note.textContent = view.note;
      range.textContent = view.range;
      range.hidden = !view.range;
      scope.textContent = view.scope;
      scope.hidden = !view.scope;
      terms.replaceChildren(...view.breakdown.map(([label, score]) => {
        const row = document.createElement('div');
        const term = document.createElement('dt');
        const amount = document.createElement('dd');
        term.textContent = label;
        amount.textContent = score;
        row.append(term, amount);
        return row;
      }));
      byId('position-signs').textContent = '＋有利于' + names[0] + '，−有利于' + names[1] + '。';
      detail.hidden = !view.breakdown.length && !view.range && !view.scope;
    }

    const update = createTracker({
      read: signal => root.VPlayBridge.request('/api/evaluation', null, signal),
      show,
    });
    root.addEventListener('vplay:render', () => update(root.VPlayBridge.getSnapshot()));
  }

  return {createTracker, presentation, teamNames, mount};
});
