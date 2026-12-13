'use strict';

const assert = require('node:assert/strict');
const {readFile} = require('node:fs/promises');
const {join, resolve} = require('node:path');
const {spawn} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/release/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');
const templateFile = process.env.VPLAY_OPENING_TEMPLATE || join(root, 'tests/fixtures/vplay-opening.east.json');

async function main() {
  const server = spawn(executable, ['--board', board, '--no-open'], {cwd: root, windowsHide: true});
  let browser;
  try {
    const url = await new Promise((ready, fail) => {
      let output = '';
      const timer = setTimeout(() => fail(Error('V-Play startup timed out')), 15_000);
      server.stdout.on('data', bytes => {
        output += bytes.toString();
        const match = /LOCAL_URL=(http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
        if (match) {
          clearTimeout(timer);
          ready(match[1]);
        }
      });
      server.stderr.on('data', bytes => {output += bytes.toString();});
      server.on('error', error => {clearTimeout(timer); fail(error);});
      server.on('exit', code => {clearTimeout(timer); fail(Error(`V-Play exit ${code}: ${output}`));});
    });
    browser = await chromium.launch({channel: 'msedge', headless: true});
    const page = await browser.newPage();
    page.setDefaultTimeout(15_000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    let confirm = true;
    let lastDialog = '';
    page.on('dialog', async dialog => {
      lastDialog = dialog.message();
      await (confirm ? dialog.accept() : dialog.dismiss());
    });
    const snapshot = () => page.evaluate(() => window.VPlayBridge.getSnapshot());
    const node = id => page.locator(`[data-node-id="${id}"]`);
    const seat = id => page.locator(`#seats [data-seat="${id}"]`);
    const status = text => page.locator('#message').filter({hasText: text}).waitFor();
    const cursor = (step, length) => page.locator('#step').filter({hasText: `${step} / ${length}`}).waitFor();
    const key = async name => {
      await page.evaluate(() => document.activeElement?.blur());
      await page.keyboard.press(name);
    };
    await page.goto(url);
    await page.locator('[data-node-id]').first().waitFor();

    const expected = JSON.parse(await readFile(templateFile, 'utf8'));
    await page.locator('#opening-file').setInputFiles(templateFile);
    await status('已导入东方布阵');
    const east = (await snapshot()).draft;
    assert.equal(east.length, 25);
    const download = page.waitForEvent('download');
    await page.locator('#opening-export').click();
    assert.deepEqual(JSON.parse(await readFile(await (await download).path(), 'utf8')), expected);
    const replacement = {...expected,slots:[...expected.slots]};
    [replacement.slots[0], replacement.slots[2]] = [replacement.slots[2], replacement.slots[0]];
    confirm = false;
    await page.locator('#opening-file').setInputFiles({
      name: 'replacement.json', mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify(replacement)),
    });
    await status('已取消导入');
    assert.match(lastDialog, /替换东方/);
    assert.deepEqual((await snapshot()).draft, east);
    confirm = true;

    await seat(2).click();
    await page.locator('#opening-file').setInputFiles(templateFile);
    await status('已导入西方布阵');
    const cross = await snapshot();
    assert.deepEqual(cross.draft.filter(piece => piece.seat === 0), east);
    const boardNodes = new Map(cross.state.board.nodes.map(n => [n.id, n]));
    const west = cross.draft.filter(piece => piece.seat === 2);
    assert.equal(west.length, 25);
    for (const piece of west) {
      const slot = boardNodes.get(piece.node).layout_slot;
      const mirrored = 5 * Math.floor(slot / 5) + (4 - slot % 5);
      assert.equal(piece.piece, expected.slots[mirrored]);
    }
    await page.locator('#opening-file').setInputFiles({
      name: 'invalid.json', mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify({...expected,template_version:999})),
    });
    await page.locator('#message.error').waitFor();
    assert.deepEqual((await snapshot()).draft, cross.draft);

    await page.locator('#accept').check();
    await page.locator('.analysis-fixtures').evaluate(element => {element.open = true;});
    await page.locator('#analysis-fixture').selectOption('F02');
    await page.locator('#analysis-fixture-load').click();
    await status('题目 F02');
    const scorePanel = page.locator('#position-evaluation[data-phase="ready"]');
    const scoreLine = page.locator('#position-result');
    await scorePanel.waitFor();
    assert.match(await scoreLine.textContent(), /南北队领先 [\d,]+ 分/);
    const currentScore = async () => {
      await scorePanel.waitFor();
      return page.locator('#position-meter').getAttribute('aria-valuenow');
    };
    const openingScore = await currentScore();
    await page.locator('#position-detail summary').click();
    assert.match(await page.locator('#position-terms').textContent(), /子力.*铁路机动.*战术压制/);
    await page.locator('#position-detail summary').click();
    await node(5).click();
    await status('合法目的地');
    assert.equal(await currentScore(),openingScore);
    await node(7).click();
    await cursor(1, 1);
    assert.notEqual(await currentScore(),openingScore);
    await key('ArrowLeft');
    await cursor(0, 1);
    assert.equal(await currentScore(),openingScore);
    await key('End');
    await cursor(1, 1);
    await key('Home');
    await cursor(0, 1);
    await page.locator('#analysis-replay-move').filter({hasText: '第 1 手'}).waitFor();

    await page.locator('#analysis-budget').focus();
    await page.keyboard.press('ArrowRight');
    assert.equal((await snapshot()).state.cursor, 0);
    await seat(1).click();
    for (let i = 0; i < 4; i++) {
      await page.locator(`#analysis-order-${i}`).selectOption(String([1,2,3,0][i]));
    }
    await page.locator('#analysis-replay-seat').click();
    assert.equal((await snapshot()).seat, 0);
    assert.equal(await page.locator('#analysis-order-0').inputValue(), '0');
    await page.locator('#analysis-depth').selectOption('2');
    await page.locator('#analysis-start').click();
    await page.locator('#analysis-replay-result').filter({hasText: '距最高分'}).waitFor();
    const before = (await snapshot()).state;
    await page.locator('#analysis-replay-route').click();
    assert.ok(await node(7).evaluate(n => n.classList.contains('analysis-target')));
    assert.equal((await snapshot()).state.revision, before.revision);
    assert.equal(await currentScore(),openingScore);

    const bait = page.locator('#analysis-other-candidates .analysis-candidate')
      .filter({has: page.locator('[data-analysis-from="5"][data-analysis-to="7"]')});
    const previewButton = bait.locator('[data-analysis-preview]');
    await previewButton.waitFor({state: 'attached'});
    await page.locator('#analysis-other-details').evaluate(details => {details.open = true;});
    await bait.locator('details').evaluate(details => {details.open = true;});
    await page.locator('#analysis-status[data-status="completed"]').waitFor();
    assert.ok(await bait.locator('details').evaluate(details => details.open), 'candidate details persist across the last search refresh');
    await previewButton.click();
    const preview = page.locator('#analysis-preview-dialog');
    const previewPosition = preview.locator('#analysis-preview-board');
    const previewStatus = preview.locator('#analysis-preview-status');
    await previewStatus.filter({hasText: '0 / 2'}).waitFor().catch(async error => { throw Error((await previewStatus.textContent()) + ' / ' + errors.join(' / '), {cause:error}); });
    assert.match(await previewPosition.locator('[data-node-id="7"]').getAttribute('aria-label'), /排长/);
    await preview.locator('#analysis-preview-next').click();
    await previewStatus.filter({hasText: '+130'}).waitFor();
    assert.match(await previewPosition.locator('[data-node-id="7"]').getAttribute('aria-label'), /师长/);
    assert.equal(await previewPosition.locator('[data-node-id="7"].analysis-target').count(), 1);
    await preview.locator('#analysis-preview-next').click();
    await previewStatus.filter({hasText: '-600'}).waitFor();
    assert.match(await previewPosition.locator('[data-node-id="7"]').getAttribute('aria-label'), /军长/);
    if (process.env.VPLAY_PREVIEW_SCREENSHOT) {
      await page.screenshot({path: process.env.VPLAY_PREVIEW_SCREENSHOT});
    }
    await preview.locator('#analysis-preview-prev').click();
    await previewStatus.filter({hasText: '+130'}).waitFor();
    await preview.locator('#analysis-preview-close').click();
    await preview.waitFor({state: 'hidden'});
    assert.deepEqual((await snapshot()).state, before);

    await seat(1).click();
    const replayAuto = page.locator('#analysis-replay-auto-toggle');
    await replayAuto.check();
    await page.locator('#analysis-best h3').filter({hasText: '最佳'}).waitFor();
    assert.equal((await snapshot()).seat, 0, 'step analysis uses the recorded acting seat');
    await page.locator('#analysis-best [data-analysis-preview]').click();
    await previewStatus.filter({hasText: '0 / 2'}).waitFor();
    const variation = preview.locator('#analysis-preview-branch');
    const startingLine = await preview.locator('#analysis-preview-summary').textContent();
    await variation.selectOption({index: 1});
    await previewStatus.filter({hasText: '0 / 2'}).waitFor();
    assert.notEqual(await preview.locator('#analysis-preview-summary').textContent(), startingLine);
    await preview.locator('#analysis-preview-close').click();
    assert.deepEqual((await snapshot()).state, before, 'switching variations only previews positions');
    await key('End');
    await cursor(1, 1);
    await page.locator('#analysis-best .analysis-empty').waitFor();
    await key('Home');
    await cursor(0, 1);
    await page.locator('#analysis-best h3').filter({hasText: '最佳'}).waitFor();
    assert.deepEqual((await snapshot()).state.history, before.history);
    await replayAuto.uncheck();

    await node(5).click();
    await status('合法目的地');
    const alternative = await page.locator('.play-node.legal:not([data-node-id="7"])').first().getAttribute('data-node-id');
    confirm = false;
    await node(alternative).click();
    await status('取消');
    assert.match(lastDialog, /替换后续/);
    assert.deepEqual((await snapshot()).state.history, before.history);
    assert.ok(await node(5).evaluate(n => n.classList.contains('selected')));
    confirm = true;
    await node(alternative).click();
    await cursor(1, 1);
    assert.equal((await snapshot()).state.history[0].to, Number(alternative));
    assert.equal(await page.locator('#analysis-replay').isHidden(), true);

    // The shipped endgame must complete ten real plies, including all six
    // first-move candidates and a rule-checked principal variation preview.
    await page.locator('.analysis-fixtures').evaluate(details => {details.open = true;});
    await page.locator('#analysis-fixture').selectOption('D10');
    await page.locator('#analysis-fixture-load').click();
    await status('题目 D10');
    await page.locator('#analysis-fixture-order').click();
    assert.equal(await page.locator('#analysis-depth').inputValue(), '10');
    await page.locator('#analysis-start').click();
    await page.locator('#analysis-status[data-status="completed"]').waitFor();
    const ten = await page.evaluate(() => window.VPlayBridge.request('/api/analysis'));
    assert.equal(ten.completed_depth, 10);
    assert.equal(ten.coverage.root_total, 6);
    assert.equal(ten.coverage.root_evaluated, 6);
    assert.ok(ten.stats.search_nodes > 0);
    const deepState = (await snapshot()).state;
    await page.locator('#analysis-best [data-analysis-preview]').click();
    await previewStatus.filter({hasText: '0 / 10'}).waitFor();
    assert.equal(await preview.locator('#analysis-preview-slider').getAttribute('max'), '10');
    await preview.locator('#analysis-preview-close').click();
    assert.deepEqual((await snapshot()).state, deepState);
    assert.deepEqual(errors, []);
    console.log('Edge workflows passed: opening export, cross-seat import, invalid template, replay shortcuts, same-position comparison, isolated variation preview, position score updates, step analysis, variation switching, safe branching, and a complete 10-ply endgame.');
  } finally {
    if (browser) await browser.close();
    if (server.exitCode === null) server.kill();
  }
}

main().catch(error => {console.error(error);process.exitCode = 1;});
