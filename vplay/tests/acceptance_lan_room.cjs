'use strict';

const assert = require('node:assert/strict');
const {join, resolve} = require('node:path');
const {spawn} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/release/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');
const listen = process.env.VPLAY_ROOM_TEST_LAN || '127.0.0.1';

function start() {
  const process = spawn(executable, ['--board', board, '--no-open'], {cwd:root, windowsHide:true});
  const ready = new Promise((resolve, reject) => {
    let captured = '';
    const timeout = setTimeout(() => reject(Error('local service did not start: ' + captured)), 12_000);
    process.stdout.on('data', chunk => {
      captured += chunk;
      const match = /LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/.exec(captured);
      if (match) { clearTimeout(timeout); resolve(match[1]); }
    });
    process.stderr.on('data', chunk => {captured += chunk;});
    process.once('error', error => {clearTimeout(timeout); reject(error);});
    process.once('exit', code => {clearTimeout(timeout); reject(Error('local service exited: ' + code + '\n' + captured));});
  });
  return {process,ready};
}

function roomRequest(invitation, op, fields = {}) {
  const url = new URL(invitation);
  return fetch(new URL('/api/room',url), {
    method:'POST',
    headers:{'Content-Type':'application/json','X-VPlay-Room-Key':url.hash.slice(1)},
    body:JSON.stringify({room_protocol:1,op,...fields}),
  }).then(async response => ({status:response.status, ...await response.json()}));
}

async function text(page, selector, pattern) {
  await page.locator(selector).filter({hasText:pattern}).waitFor();
}

async function play(page, move) {
  const node = id => page.locator('#net-room-board [data-node-id="' + id + '"]');
  await node(move.from).click();
  await node(move.to).click();
}

async function main() {
  const host = start();
  const guest = start();
  let browser;
  try {
    const [hostUrl, guestUrl] = await Promise.all([host.ready,guest.ready]);
    browser = await chromium.launch({channel:'msedge',headless:true});
    const home = await browser.newPage();
    const away = await browser.newPage();
    const browserGuest = await browser.newPage();
    const pageErrors = [];
    for (const page of [home, away, browserGuest]) {
      page.setDefaultTimeout(15_000);
      page.on('pageerror', error => pageErrors.push(error.message));
    }
    await Promise.all([home.goto(hostUrl),away.goto(guestUrl)]);
    await home.locator('#net-room-open').click();
    await home.locator('#net-room-listen').fill(listen);
    await home.locator('#net-room-accept').check();
    await home.locator('#net-room-create button').click();
    await text(home,'#net-room-turn',/轮到你.*东方/);
    const invites = home.locator('#net-invite-links input');
    assert.equal(await invites.count(), 2);
    const eastInvite = await invites.nth(0).inputValue();
    const northInvite = await invites.nth(1).inputValue();
    assert.equal(new URL(eastInvite).hostname,listen);
    assert.notEqual(new URL(eastInvite).hash,new URL(northInvite).hash);

    await away.locator('#net-room-open').click();
    await away.locator('#net-room-link').fill(northInvite);
    await away.locator('#net-room-join button').click();
    await text(away,'#net-room-turn',/等待.*东方/);
    await browserGuest.goto(northInvite);
    await text(browserGuest,'#net-room-turn',/等待.*东方/);
    const original = (await roomRequest(eastInvite,'state')).result;
    assert.equal(original.pieces.length,100);
    assert.equal(original.evaluation.score,original.evaluation.breakdown.total);
    await text(home,'#net-room-evaluation',/分/);
    assert.deepEqual(original.seats_controlled,[0,2]);
    const first = original.legal[0];
    assert.ok(first);
    const denied = await roomRequest(northInvite,'play',{revision:0,from:first.from,to:first.to});
    assert.equal(denied.status,400);
    assert.match(denied.error,/没有轮到/);

    await away.locator('#net-room-depth').selectOption('1');
    await away.locator('#net-room-auto').check();
    await play(home,first);
    await text(away,'#net-room-turn',/轮到你.*北方/);
    await text(browserGuest,'#net-room-history','1 / 1');
    await text(away,'#net-room-analysis',/完成 1 层/);
    await away.locator('#net-room-auto').uncheck();
    const turn = (await roomRequest(northInvite,'state')).result;
    assert.equal(turn.latest,1);
    const second = turn.legal[0];
    assert.ok(second);
    const stale = await roomRequest(northInvite,'play',{revision:0,from:second.from,to:second.to});
    assert.equal(stale.status,400);
    assert.match(stale.error,/已更新/);
    await play(away,second);
    await text(home,'#net-room-turn',/轮到你.*西方/);
    const two = (await roomRequest(eastInvite,'state')).result;
    assert.equal(two.latest,2);
    assert.deepEqual(two.history.map(move=>move.seat),[0,1]);
    assert.deepEqual((await roomRequest(eastInvite,'state',{since_revision:two.revision})).result,
      {unchanged:true,room_protocol:1});

    await away.locator('#net-room-depth').selectOption('1');
    await away.locator('#net-room-analyze').click();
    await text(away,'#net-room-analysis',/完成 1 层/);
    await away.locator('#net-room-candidates button').first().click();
    await away.locator('#net-room-next-pv').click();
    await text(away,'#net-room-frame','1 / 1');
    await away.locator('#net-room-exit-pv').click();

    await away.locator('#net-room-cursor').evaluate(element => {
      element.value = '0';
      element.dispatchEvent(new Event('change',{bubbles:true}));
    });
    await text(away,'#net-room-history','0 / 2');
    await text(home,'#net-room-history','2 / 2');
    assert.equal((await roomRequest(eastInvite,'state')).result.latest,2);
    await away.locator('#net-room-forward').click();
    await text(away,'#net-room-history','2 / 2');

    await away.locator('#net-room-undo').click();
    await text(home,'#net-room-vote','1 / 2');
    assert.equal((await roomRequest(eastInvite,'state')).result.latest,2);
    await home.locator('#net-room-yes').click();
    await text(away,'#net-room-history','1 / 1');
    const exported = (await roomRequest(eastInvite,'save')).result;
    assert.equal(exported.format,'junqi-vplay');
    assert.equal(exported.actions.length,1);
    assert.deepEqual(exported.actions,[{seat:0,from:first.from,to:first.to}]);

    await home.reload();
    await home.locator('#net-room-open').click();
    await text(home,'#net-room-history','1 / 1');
    assert.equal(await home.locator('#net-invite-links input').nth(0).inputValue(),eastInvite);
    await home.locator('#net-room-stop').click();
    await text(home,'#net-room-alert',/已关闭/);
    await text(away,'#net-room-alert',/无法连接/);
    assert.deepEqual(pageErrors,[]);
    console.log('LAN ' + listen + ': 2 independent desktop service processes and a third browser client, real moves, ownership, stale turns, independent replay, analysis preview, unanimous undo and export passed.');
  } finally {
    if (browser) await browser.close();
    for (const app of [host,guest]) app.process.kill();
  }
}

main().catch(error => {console.error(error);process.exitCode=1;});
