'use strict';

const assert = require('node:assert/strict');
const {join, resolve} = require('node:path');
const {spawn} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/release/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');

function localUrl(server) {
  return new Promise((ready, fail) => {
    let output = '';
    const timer = setTimeout(() => fail(Error('V-Play startup timed out: ' + output)), 15_000);
    server.stdout.on('data', bytes => {
      output += bytes;
      const match = /LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) {
        clearTimeout(timer);
        ready(match[1]);
      }
    });
    server.stderr.on('data', bytes => { output += bytes; });
    server.on('error', error => { clearTimeout(timer); fail(error); });
    server.on('exit', code => { clearTimeout(timer); fail(Error('V-Play exit ' + code + ': ' + output)); });
  });
}

async function main() {
  const server = spawn(executable, ['--board', board, '--no-open'], {cwd:root, windowsHide:true});
  let browser;
  try {
    const url = await localUrl(server);
    browser = await chromium.launch({channel:'msedge',headless:true});
    const page = await browser.newPage();
    page.setDefaultTimeout(5_000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('dialog', dialog => dialog.accept());
    const refresh = () => page.waitForFunction(() => window.VPlayBridge?.getSnapshot().state);
    const state = () => page.evaluate(() => window.VPlayBridge.getSnapshot().state);
    const send = body => page.evaluate(async command => {
      const {request} = window.VPlayBridge;
      const current = await request('/api/state');
      return request('/api/command',{revision:current.revision,...command});
    }, body);
    const node = id => page.locator(`#board [data-node-id="${id}"]`);
    const switchTo = id => page.locator(`[data-variation-switch="${id}"]`).click();

    await page.goto(url);
    await refresh();
    await send({op:'quick_start',mode:'open',human_seat:0,seed:83});
    const {moves} = await send({op:'legal',seat:0});
    const [original, alternative] = moves;
    assert.ok(original && alternative);
    await send({op:'computer_play',from:original.from,to:original.to});
    await send({op:'seek',cursor:0});
    await page.reload();
    await refresh();

    async function forkMove(move) {
      await page.locator('#fork-cursor').click();
      await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.branch?.at==='cursor');
      await page.locator('#computer-pause').click();
      await node(move.from).click();
      await node(move.to).click();
      await page.locator('#history [data-cursor="1"]').waitFor();
      const game = await state();
      assert.equal(game.history[0].from,move.from);
      assert.equal(game.history[0].to,move.to);
      return game;
    }

    const first = await forkMove(alternative);
    await page.locator('#restore-replay').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.branch==null);
    const second = await forkMove(original);
    await page.locator('[data-variation-switch]').nth(2).waitFor();
    const firstId = first.variation_tree.active_id;
    const secondId = second.variation_tree.active_id;
    assert.notEqual(firstId,secondId);
    assert.equal(second.variation_tree.nodes.length,3);

    await switchTo(firstId);
    await page.waitForFunction(id => window.VPlayBridge.getSnapshot().state.variation_tree?.active_id===id,firstId);
    const switched = await state();
    assert.deepEqual(switched.history,first.history);
    assert.deepEqual(switched.pieces,first.pieces);
    assert.ok(await node(alternative.to).locator('.piece').count());
    assert.equal(await page.locator('#history [data-cursor="1"]').count(),1);
    assert.equal(await page.locator('[data-variation-switch][aria-current="true"]').getAttribute('data-variation-switch'),String(firstId));

    await page.locator('#first').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.cursor===0);
    await page.locator('#analysis-depth').selectOption('1');
    await page.locator('#analysis-start').click();
    await page.locator('#analysis-review-count').filter({hasText:'1'}).waitFor();
    await page.locator('#last').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.cursor===1);
    await switchTo(secondId);
    await page.waitForFunction(id => window.VPlayBridge.getSnapshot().state.variation_tree?.active_id===id,secondId);
    assert.equal(await page.locator('#analysis-review-count').textContent(),'0');
    await switchTo(firstId);
    await page.waitForFunction(id => window.VPlayBridge.getSnapshot().state.variation_tree?.active_id===id,firstId);
    assert.equal(await page.locator('#analysis-review-count').textContent(),'1');

    const downloaded = page.waitForEvent('download');
    await page.locator('#save').click();
    const path = await (await downloaded).path();
    await page.locator('#load').setInputFiles(path);
    await page.locator('#message').filter({hasText:'完整重放并加载'}).waitFor();
    assert.equal((await state()).variation_tree.nodes.length,3);
    await page.locator(`[data-variation-delete="${secondId}"]`).click();
    await page.waitForFunction(id => !window.VPlayBridge.getSnapshot().state.variation_tree?.nodes.some(node=>node.id===id),secondId);
    assert.deepEqual((await state()).history,first.history);
    assert.deepEqual(errors,[]);
    console.log('Edge variants passed: sibling moves, restored board and history, saved tree and independent deletion.');
  } finally {
    try { await browser?.close(); } finally { server.kill(); }
  }
}

main().catch(error => { console.error(error); process.exitCode=1; });
