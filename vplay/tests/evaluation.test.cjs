'use strict';

const assert = require('node:assert/strict');
const {test} = require('node:test');
const {createTracker, presentation, teamNames} = require('../web/evaluation.js');

const seats = ['东方', '北方', '西方', '南方'].map((name, id) => ({name, id}));
const snapshot = (revision, dark = null, editing = false) => ({
  state: {revision, has_session: true, dark, seats, rules: {seat_teams: [0, 1, 0, 1]}},
  editing,
});

test('the score direction stays fixed to the teams, including when seat assignments are reordered', () => {
  assert.deepEqual(teamNames(snapshot(1).state), ['东西队', '南北队']);
  assert.deepEqual(teamNames({...snapshot(1).state, rules: {seat_teams: [1, 0, 1, 0]}}),
    ['南北队', '东西队']);
  const names = ['东西队', '南北队'];
  assert.deepEqual(presentation({mode: 'open', score: 280}, names).result, '东西队领先 280 分');
  assert.equal(presentation({mode: 'open', score: -4000}, names).result, '南北队领先 4,000 分');
  assert.equal(presentation({mode: 'open', score: -4000}, names).meter, -2000);
  assert.equal(presentation({mode: 'open', score: 0}, names).result, '均势 · 0 分');
});

test('dark score includes the basis of the estimate and reports uncertainty across a tie', () => {
  const view = presentation({
    mode: 'dark', score: 84, samples: 32, range: [-420, 370], partial_snapshot: true,
    breakdown: {material: 90, rail_mobility: -6, total: 84},
  }, ['东西队', '南北队']);
  assert.equal(view.result, '东西队估计领先 84 分');
  assert.equal(view.note, '四暗估算 · 32 个样本 · 样本跨越均势');
  assert.equal(view.range, '样本分差范围：南北队领先 420 分至东西队领先 370 分');
  assert.match(view.scope, /手工摆入/);
  assert.equal(presentation({mode: 'dark', score: -258, range: [-320,-120]},
    ['东西队', '南北队']).range, '样本分差范围：南北队领先 120–320 分');
  assert.equal(presentation({mode: 'dark', score: 70, range: [25,115]},
    ['东西队', '南北队']).range, '样本分差范围：东西队领先 25–115 分');
  assert.equal(presentation({mode: 'dark', score: 70, range: [70,70]},
    ['东西队', '南北队']).range, '样本分差范围：东西队领先 70 分');
  assert.deepEqual(view.breakdown, [['子力', '+90'], ['铁路机动', '−6']]);
  assert.throws(() => presentation({mode: 'dark', score: null}, ['东西队', '南北队']));
});

test('requests only when the recorded position or view changes and discards obsolete results', async () => {
  const events = [];
  const reads = [];
  const tracker = createTracker({
    read: signal => new Promise((resolve, reject) => reads.push({signal, resolve, reject})),
    show: (phase, value) => events.push([phase, value?.score]),
  });
  const flush = () => new Promise(setImmediate);

  tracker(snapshot(4));
  tracker(snapshot(4));
  await flush();
  assert.equal(reads.length, 1, 'new focus and UI details can redraw the same position');

  tracker(snapshot(5, {perspective: 1}));
  await flush();
  assert.equal(reads[0].signal.aborted, true);
  reads[0].resolve({revision: 4, evaluation: {mode: 'open', score: 100}});
  reads[1].resolve({revision: 5, evaluation: {mode: 'dark', score: -550}});
  await flush();
  assert.deepEqual(events, [['loading', undefined], ['loading', undefined], ['ready', -550]]);

  tracker(snapshot(6, {perspective: 1}));
  await flush();
  reads[2].resolve({revision: 7, evaluation: {mode: 'dark', score: 200}});
  await flush();
  assert.equal(events.at(-1)[0], 'stale');
  tracker(snapshot(6, null, true));
  assert.equal(events.at(-1)[0], 'hidden');
});
