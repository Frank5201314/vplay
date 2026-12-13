'use strict';

const assert = require('node:assert/strict');
const {join, resolve} = require('node:path');
const {spawn} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/release/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');
const jgs = process.env.VPLAY_JGS_FIXTURE || join(root, 'tests/fixtures/sample_layout_only.jgs');

async function main() {
  const server = spawn(executable, ['--board', board, '--no-open'], {cwd:root, windowsHide:true});
  let browser;
  try {
    const url = await new Promise((ready, fail) => {
      let output = '';
      const timer = setTimeout(() => fail(Error('V-Play startup timed out')), 15_000);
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
    browser = await chromium.launch({channel:'msedge', headless:true});
    const page = await browser.newPage();
    page.setDefaultTimeout(20_000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('dialog', dialog => dialog.accept());
    const state = () => page.evaluate(() => window.VPlayBridge.getSnapshot().state);
    const node = id => page.locator('[data-node-id="' + id + '"]');
    await page.goto(url);

    await page.locator('#quick-start').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.computer?.can_play);
    const opening = await state();
    assert.equal(opening.computer.human_seat, 0);
    assert.equal(opening.pieces.length, 100);
    const own = opening.pieces.filter(piece => piece.seat === 0);
    assert.equal(own.length, 25);
    assert.equal(opening.pieces.filter(piece => piece.piece == null).length, 75);
    assert.equal(await page.locator('#view-open').isDisabled(), true);
    const legal = await page.evaluate(() => window.VPlayBridge.command({op:'legal', seat:0}));
    const move = legal.moves[0];
    assert.ok(move);
    await page.locator('#computer-pause').click();
    await node(move.from).click();
    await node(move.to).click();
    await page.locator('#computer-status').filter({hasText:'电脑已暂停'}).waitFor();
    const waiting = await state();
    assert.equal(waiting.history.length, 1);
    assert.equal(waiting.computer.active_seat, 1);
    const enemy = waiting.pieces.find(piece => piece.seat === 1);
    await node(enemy.node).click();
    await page.locator('#dark-mark-dialog').waitFor();
    await page.locator('#dark-mark-close').click();
    assert.equal((await state()).history.length, 1);
    await page.locator('#computer-pause').click();
    await page.waitForFunction(() => {
      const game = window.VPlayBridge.getSnapshot().state;
      return game.computer?.can_play && game.history.length >= 4;
    });
    const played = await state();
    assert.deepEqual(new Set(played.history.slice(0,4).map(item => item.seat)), new Set([0,1,2,3]));
    assert.equal(played.history[0].from, move.from);
    assert.equal(played.history[0].to, move.to);

    await page.locator('#undo').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.cursor === 0);
    assert.deepEqual((await state()).history, played.history);
    assert.deepEqual((await state()).pieces, opening.pieces);
    await page.locator('#dark-start').click();
    await page.locator('#dark-status[data-status="done"]').waitFor();
    await page.locator('#dark-results [data-dark-candidate]').first().waitFor();
    await page.locator('#next').click();
    await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.cursor === 1);
    await page.locator('#last').click();
    await page.waitForFunction(() => {
      const game = window.VPlayBridge.getSnapshot().state;
      return game.cursor === game.history.length;
    });

    await page.locator('#quick-start').click();
    await page.waitForFunction(initialRevision => {
      const game = window.VPlayBridge.getSnapshot().state;
      return game.revision !== initialRevision && game.cursor === 0 && game.computer?.can_play;
    }, played.revision);
    assert.notDeepEqual((await state()).pieces, opening.pieces);

    await page.locator('#quick-mode').selectOption('open');
    await page.locator('#quick-seat').selectOption('2');
    await page.locator('#quick-start').click();
    await page.waitForFunction(() => {
      const game = window.VPlayBridge.getSnapshot().state;
      return game.computer?.human_seat === 2 && !game.dark;
    });
    assert.equal((await state()).pieces.filter(piece => piece.piece != null).length, 100);
    assert.equal(await page.locator('#analysis-order-0').isVisible(), false);
    await page.locator('#analysis-depth').selectOption('1');
    await page.locator('#analysis-start').click();
    await page.waitForFunction(() => parseInt(document.getElementById('analysis-depth-done').textContent,10) >= 1);
    assert.match(await page.locator('#analysis-best').innerText(), /最佳/);

    await page.locator('#jgs-file').setInputFiles(jgs);
    await page.locator('#jgs-source').waitFor();
    const original = await state();
    await page.locator('#fork-opening').click();
    await page.waitForFunction(() => {
      const game = window.VPlayBridge.getSnapshot().state;
      return game.computer && game.branch?.at === 'opening';
    });
    assert.equal((await state()).pieces.length, 100);
    await page.locator('#restore-replay').click();
    await page.locator('#jgs-source').waitFor();
    assert.equal((await state()).jgs.name, original.jgs.name);
    assert.deepEqual((await state()).history, original.history);

    if (original.history.length > 0) {
      await page.locator('#next').click();
      await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.cursor === 1);
      const viewed = await state();
      await page.locator('#fork-cursor').click();
      await page.waitForFunction(() => window.VPlayBridge.getSnapshot().state.branch?.at === 'cursor');
      assert.equal((await state()).branch.source_cursor, 1);
      await page.locator('#restore-replay').click();
      await page.locator('#jgs-source').waitFor();
      assert.equal((await state()).cursor, viewed.cursor);
      assert.deepEqual((await state()).history, viewed.history);
    }

    assert.deepEqual(errors, []);
    console.log('Edge quick play passed: randomized legal 100-piece start, masked opponents, pause and resume, computer plies, marking, open and dark analysis, undo, replay, and independent JGS forks.');
  } finally {
    try { await browser?.close(); } finally { server.kill(); }
  }
}

main().catch(error => { console.error(error); process.exitCode=1; });
