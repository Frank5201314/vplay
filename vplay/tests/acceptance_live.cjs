'use strict';

const assert = require('node:assert/strict');
const {spawn} = require('node:child_process');
const {readFile} = require('node:fs/promises');
const {createServer} = require('node:http');
const {join, resolve} = require('node:path');
const {setTimeout: pause} = require('node:timers/promises');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/release/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');

async function launchApp(child) {
  return new Promise((resolve, reject) => {
    let output = '';
    const timer = setTimeout(() => reject(Error('V-Play startup timed out')), 15_000);
    const fail = error => {
      clearTimeout(timer);
      reject(error);
    };
    child.stdout.on('data', bytes => {
      output += bytes.toString();
      const match = /LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    child.stderr.on('data', bytes => {output += bytes.toString();});
    child.once('error', fail);
    child.once('exit', code => fail(Error(`V-Play exited with ${code}: ${output}`)));
  });
}

async function waitFor(read, description) {
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    const result = await read();
    if (result) return result;
    await pause(50);
  }
  throw Error(`Timed out waiting for ${description}`);
}

async function main() {
  let response = {status: 503, body: 'not ready'};
  const requests = [];
  const feedHost = createServer((req, res) => {
    const absentHeaders = ['x-vplay-token', 'cookie', 'authorization', 'referer'];
    requests.push({
      path: req.url,
      method: req.method,
      origin: req.headers.origin,
      sensitiveHeaders: absentHeaders.filter(header => Object.hasOwn(req.headers, header)),
    });
    if (req.method !== 'GET' || req.url !== '/game.json') {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(response.status, {
      'Access-Control-Allow-Origin': '*',
      'Cache-Control': 'no-store',
      'Content-Type': 'application/json; charset=utf-8',
    });
    res.end(response.body);
  });
  await new Promise((resolve, reject) => {
    feedHost.once('error', reject);
    feedHost.listen(0, '127.0.0.1', resolve);
  });
  const feedUrl = `http://127.0.0.1:${feedHost.address().port}/game.json`;
  const child = spawn(executable, ['--board', board, '--no-open'], {cwd: root, windowsHide: true});
  let browser;
  try {
    const appUrl = await launchApp(child);
    const appOrigin = new URL(appUrl).origin;
    browser = await chromium.launch({channel: 'msedge', headless: true});
    const context = await browser.newContext({acceptDownloads: true});
    const unexpected = [];
    await context.route('**/*', route => {
      const url = new URL(route.request().url());
      if (url.origin === appOrigin || url.href === feedUrl || url.protocol === 'data:') {
        return route.continue();
      }
      unexpected.push(url.href);
      return route.abort();
    });
    await context.addCookies([{name: 'vplay_live_test_cookie', value: 'present', url: appUrl}]);
    assert.equal((await context.cookies(feedUrl))[0]?.name, 'vplay_live_test_cookie');
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    const pageErrors = [];
    const browserCommands = [];
    page.on('pageerror', error => {pageErrors.push(error.message); console.error(error.message);});
    page.on('request', req => {
      if (req.method() === 'POST' && req.url() === appUrl + 'api/command') {
        browserCommands.push(req.postDataJSON());
      }
    });
    await page.goto(appUrl);
    await page.locator('[data-node-id]').first().waitFor();
    const token = await page.locator('meta[name=vplay-token]').getAttribute('content');
    const api = async (endpoint, body) => {
      const res = await fetch(appUrl + endpoint, {
        method: body ? 'POST' : 'GET',
        headers: {'X-VPlay-Token': token, ...(body && {'Content-Type': 'application/json'})},
        ...(body && {body: JSON.stringify(body)}),
      });
      if (!res.ok) throw Error(`HTTP ${res.status} from ${endpoint}: ${await res.text()}`);
      return res.json();
    };
    const command = async (op, fields) => {
      const {revision} = await api('api/state');
      return api('api/command', {op, revision, ...fields});
    };
    const {initial_pieces: pieces} = JSON.parse(await readFile(join(root, 'tests/fixtures/open-analysis/f02.json'), 'utf8'));
    const {rules} = await api('api/state');
    await command('new', {accepted: true, rules, pieces});
    const first = await api('api/save');
    assert.equal(first.save_version, 3);
    await command('play', {seat: 0, from: 5, to: 7});
    const second = await api('api/save');
    await command('play', {seat: 1, from: 9, to: 7});
    const third = await api('api/save');
    await command('new', {accepted: true, rules, pieces: [{node: 66, seat: 3, piece: '连长'}]});
    const originalLocal = await api('api/save');
    const fullFixture = JSON.parse(await readFile(join(root, 'tests/fixtures/open-analysis-performance/perf_100_confirmed.json'), 'utf8'));
    await command('new', {accepted: true, rules, pieces: fullFixture.initial_pieces});
    const deepFirst = await api('api/save');
    const occupied = new Set(deepFirst.initial_pieces.map(piece=>piece.node));
    const quiet = (await command('legal', {seat: 0})).moves.find(move=>!occupied.has(move.to));
    assert.ok(quiet, 'the full-board test fixture needs one quiet move');
    await command('play', {seat: 0, from: quiet.from, to: quiet.to});
    const deepSecond = await api('api/save');
    await command('load', {json: JSON.stringify(originalLocal)});
    await page.reload();
    await page.locator('[data-node-id]').first().waitFor();
    assert.equal(await page.locator('.piece').count(), 1);

    const serve = (sequence, activeSeat, save, gameId = 'public-fixture', turnOrder) => {
      response = {status: 200, body: JSON.stringify({
        format: 'junqi-vplay-live', live_version: 1, game_id: gameId,
        sequence, active_seat: activeSeat, turn_order: turnOrder, save,
      })};
    };
    const visibleStatus = name =>
      page.locator(`#live-status[data-status="${name}"]`).waitFor();
    const expectCursor = (cursor, length) =>
      page.locator('#step').filter({hasText: `${cursor} / ${length}`}).waitFor();
    const analysisRequests = () => browserCommands.filter(({op}) => op === 'analysis_start');
    const newFetch = async change => {
      const previous = requests.length;
      change();
      await waitFor(() => requests.length > previous, 'new public-feed request');
    };

    serve(100, 0, first);
    await page.locator('#live-panel summary').click();
    await page.locator('#live-url').fill(feedUrl);
    await page.locator('#live-start').click();
    await visibleStatus('synced');
    await expectCursor(0, 0);
    assert.deepEqual(await api('api/save'), first);
    const initialRevision = (await api('api/state')).revision;
    assert.equal(await page.locator('#board').getAttribute('aria-disabled'), 'true');
    await page.locator('[data-node-id="5"]').dispatchEvent('click');
    await page.locator('[data-node-id="7"]').dispatchEvent('click');
    assert.equal(browserCommands.some(({op}) => op === 'play'), false);
    await assert.rejects(command('play', {seat: 0, from: 5, to: 7}), /HTTP 400/);
    assert.deepEqual(await api('api/save'), first, 'board clicks cannot play into a followed replay');
    assert.equal(await page.locator('#live-auto-analysis').isChecked(), false);
    assert.equal(analysisRequests().length, 0);
    await page.locator('#live-auto-analysis').check();
    await newFetch(() => {});
    assert.equal(analysisRequests().length, 0, 'auto-analysis requires a user-selected four-seat order');
    assert.equal((await api('api/state')).revision, initialRevision, 'a repeated sequence must not replace the snapshot');

    await newFetch(() => serve(100, 1, first));
    await visibleStatus('stale');
    assert.equal((await api('api/state')).live.active_seat, 0);
    assert.equal((await api('api/state')).revision, initialRevision);
    serve(100, 0, first);
    await page.locator('#live-retry').click();
    await visibleStatus('synced');

    for (let i = 0; i < 4; i++) {
      await page.locator(`#analysis-order-${i}`).selectOption(String(i));
    }
    await page.locator('#analysis-depth').selectOption('1');
    serve(101, 1, second);
    await expectCursor(1, 1);
    assert.deepEqual(await api('api/save'), second);
    const revisionAfterAdvance = (await api('api/state')).revision;
    const autoReport = await waitFor(async () => {
      const report = await api('api/analysis');
      return report.revision === revisionAfterAdvance && report.parameters?.root_seat === 1 &&
        report.status === 'completed' && report.stats.search_nodes > 0 && report;
    }, 'completed real analysis for the newest public position and acting seat');
    assert.deepEqual(autoReport.parameters.order, [1, 2, 3, 0]);
    assert.equal(autoReport.completed_depth, 1);
    assert.ok(analysisRequests().length > 0);
    assert.deepEqual(await api('api/save'), second, 'automatic analysis must leave the public replay intact');

    await page.locator('#live-pause').click();
    await page.locator('#live-status[data-status="synced"][data-view="paused"]').waitFor();
    assert.equal((await api('api/state')).live.following_latest, false);
    assert.equal(await page.locator('#live-auto-analysis').isChecked(), true);
    assert.equal(await page.locator('#live-auto-analysis').isDisabled(), true);
    assert.equal(await page.locator('#timeline').isDisabled(), false, 'paused replay can seek');
    assert.equal(await page.locator('#reset').isDisabled(), true, 'paused replay is still read-only');
    const analysisCountBeforePauseUpdate = analysisRequests().length;

    const invalid = structuredClone(third);
    invalid.actions[1].to = 65535;
    await newFetch(() => serve(102, 2, invalid));
    await visibleStatus('stale');
    await expectCursor(1, 1);
    assert.equal((await api('api/state')).revision, revisionAfterAdvance);
    assert.deepEqual(await api('api/save'), second, 'an invalid Rust replay must leave the last good result intact');

    serve(102, 2, third);
    await page.locator('#live-retry').click();
    await visibleStatus('synced');
    await expectCursor(1, 2);
    await page.locator('#live-meta').filter({hasText:'当前第 1 步 · 最新第 2 步'}).waitFor();
    const paused = await api('api/state');
    assert.equal(paused.live.following_latest, false);
    assert.equal(paused.live.active_seat, 2, 'the source acting seat is retained for resume');
    assert.equal(paused.revision, revisionAfterAdvance, 'appending unseen history leaves the displayed analysis revision intact');
    assert.equal(await page.evaluate(()=>window.VPlayBridge.getSnapshot().seat), 1, 'source updates preserve the selected analysis seat while paused');
    assert.deepEqual(await api('api/save'), {...third,cursor:1});
    const pausedReport = await api('api/analysis');
    assert.equal(pausedReport.id, autoReport.id);
    assert.equal(pausedReport.revision, autoReport.revision);
    assert.equal(analysisRequests().length, analysisCountBeforePauseUpdate, 'auto-analysis stays suspended while paused');

    await page.locator('[data-seat="3"]').click();
    assert.equal(await page.evaluate(()=>window.VPlayBridge.getSnapshot().seat), 3);
    await page.locator('#prev').click();
    await expectCursor(0, 2);
    await page.locator('#live-resume').click();
    await expectCursor(2, 2);
    await page.locator('#live-status[data-view="latest"]').waitFor();
    assert.equal((await api('api/state')).live.following_latest, true);
    assert.equal(await page.evaluate(()=>window.VPlayBridge.getSnapshot().seat), 2);
    assert.equal(await page.locator('#live-auto-analysis').isChecked(), true);
    assert.equal(await page.locator('#live-auto-analysis').isDisabled(), false);
    assert.deepEqual(await api('api/save'), third);
    const goodRevision = (await api('api/state')).revision;
    await newFetch(() => {response = {status: 503, body: '{"error":"fixture offline"}'};});
    await visibleStatus('stale');
    await expectCursor(2, 2);
    assert.equal(await page.locator('#live-board-stale').isVisible(), true);
    assert.equal((await api('api/state')).revision, goodRevision);
    assert.deepEqual(await api('api/save'), third);

    const download = page.waitForEvent('download');
    await page.locator('#save').click();
    const backup = JSON.parse(await readFile(await (await download).path(), 'utf8'));
    assert.deepEqual(backup, third);
    await page.locator('#live-stop').click();
    await visibleStatus('idle');
    assert.deepEqual(await api('api/save'), originalLocal, 'disconnect must restore the prior local workspace');
    assert.equal(await page.locator('.piece').count(), 1);

    response = {status: 200, body: JSON.stringify(first)};
    await page.locator('#live-start').click();
    await visibleStatus('synced');
    assert.equal((await api('api/state')).live.active_seat, null);
    const beforeDirect = analysisRequests().length;
    await page.locator('#live-auto-analysis').check();
    await newFetch(() => {response = {status: 200, body: JSON.stringify(second)};});
    await expectCursor(1, 1);
    assert.equal((await api('api/state')).live.active_seat, null);
    assert.equal(analysisRequests().length, beforeDirect, 'plain saves must never infer an acting seat');
    await page.locator('#live-stop').click();
    await visibleStatus('idle');
    assert.deepEqual(await api('api/save'), originalLocal);

    await page.locator('#live-interval').selectOption('1000');
    serve(200, 0, deepFirst, 'deep-fixture', [2,3,0,1]);
    await page.locator('#live-start').click();
    await visibleStatus('synced');
    await expectCursor(0, 0);
    assert.deepEqual((await api('api/state')).live.turn_order, [0,1,2,3]);
    for (let i = 0; i < 4; i++) await page.locator(`#analysis-order-${i}`).selectOption('');
    await page.locator('#analysis-depth').selectOption('10');
    await page.locator('#analysis-budget').fill('250000');
    await page.locator('#live-auto-analysis').check();
    const deep = await waitFor(async () => {
      const report = await api('api/analysis');
      return report.status === 'running' && report.parameters?.max_depth === 10 && report;
    }, 'active deep search started from publisher order');
    assert.deepEqual(deep.parameters.order, [0,1,2,3]);

    serve(201, 1, deepSecond, 'deep-fixture', [0,1,2,3]);
    await expectCursor(1, 1);
    const deepRevision = (await api('api/state')).revision;
    assert.notEqual(deepRevision, deep.revision, 'a poll updates the session during a long Rust analysis');
    const newer = await waitFor(async () => {
      const report = await api('api/analysis');
      return report.id > deep.id && report.revision === deepRevision && report;
    }, 'replacement 10-layer analysis for the new position');
    assert.deepEqual(newer.parameters.order, [1,2,3,0]);
    assert.equal(newer.parameters.max_depth, 10);
    assert.ok(!['failed','stale'].includes(newer.status), newer.stop_reason);
    assert.deepEqual(await api('api/save'), deepSecond);

    serve(202, 1, deepSecond, 'deep-fixture', [1,2,3,0]);
    await page.locator('#live-meta').filter({hasText:'序号 202'}).waitFor();
    assert.equal((await api('api/state')).revision, deepRevision, 'a sequence-only publisher heartbeat leaves position revision intact');
    assert.equal((await api('api/analysis')).id, newer.id, 'no duplicate engine job follows an unchanged position');

    // A deep search can withdraw an earlier layer after encountering an unresolved rule.
    // Check the new position's verified variation at a stable, fully reported depth.
    await page.locator('#analysis-depth').selectOption('1');
    const settled = await waitFor(async () => {
      const report = await api('api/analysis');
      return report.id > newer.id && report.revision === deepRevision &&
        report.status === 'completed' && report.parameters.max_depth === 1 && report;
    }, 'verified analysis after choosing a shallower depth for the received position');
    assert.equal(settled.completed_depth, 1);
    const best = settled.candidates[0];
    assert.ok(best.pv.length > 0);
    const preview = await command('analysis_preview', {
      id: settled.id, depth: settled.completed_depth, from: best.action.from, to: best.action.to,
    });
    assert.deepEqual(preview.frames[1].action,best.action);
    assert.deepEqual(await api('api/save'), deepSecond);
    await page.locator('#live-stop').click();
    await visibleStatus('idle');
    assert.deepEqual(await api('api/save'), originalLocal);

    assert.ok(requests.length >= 4);
    for (const request of requests) {
      assert.equal(request.method, 'GET');
      assert.equal(request.path, '/game.json');
      assert.equal(request.origin, appOrigin);
      assert.deepEqual(request.sensitiveHeaders, [], 'public requests must omit cookies, credentials and referrer');
    }
    assert.deepEqual(unexpected, []);
    assert.deepEqual(pageErrors, []);
    console.log('Edge public-feed acceptance passed: CORS isolation, publisher and manual order, 10-layer job replacement, heartbeat retention, paused review and resume, backup, local restore.');
  } finally {
    if (browser) await browser.close();
    if (child.exitCode === null) child.kill();
    feedHost.closeAllConnections();
    await new Promise(resolve => feedHost.close(resolve));
  }
}

main().catch(error => {console.error(error);process.exitCode = 1;});
