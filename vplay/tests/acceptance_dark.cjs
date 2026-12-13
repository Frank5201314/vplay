'use strict';

const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const {readFile} = require('node:fs/promises');
const {basename, join, resolve} = require('node:path');
const {spawn} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const root = resolve(__dirname, '../..');
const executable = process.env.VPLAY_EXE || join(root, 'target/debug/junqi-play.exe');
const board = process.env.VPLAY_BOARD || join(root, 'data/vplay-board.json');
const jgs = process.env.VPLAY_JGS_FIXTURE;
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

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
    browser = await chromium.launch({channel:'msedge', headless:true});
    const page = await browser.newPage({viewport:{width:1440,height:900}});
    page.setDefaultTimeout(20_000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('dialog', dialog => dialog.accept());
    const state = () => page.evaluate(() => window.VPlayBridge.getSnapshot().state);
    const node = id => page.locator(`#board [data-node-id="${id}"]`);
    const seat = id => page.locator(`#seats [data-seat="${id}"]`);
    const message = text => page.locator('#message').filter({hasText:text}).waitFor();
    const cursor = text => page.locator('#step').filter({hasText:text}).waitFor();
    const jumpTo = async index => {
      await page.locator(`#history [data-cursor="${index}"]`).click();
      await page.waitForFunction(cursor => window.VPlayBridge.getSnapshot().state.cursor === cursor,index);
    };
    const analyze = async () => {
      const response = page.waitForResponse(answer => answer.url().endsWith('/api/command') &&
        answer.request().postDataJSON().op === 'dark_analyze');
      await page.locator('#dark-start').click();
      const result = await response;
      const body = await result.json();
      assert.ok(result.ok(),body.error);
      await page.locator('#dark-status[data-status="done"]').waitFor();
      return body.dark_analysis;
    };
    const mark = async (id,kind,piece) => {
      await node(id).click();
      await page.locator('#dark-mark-dialog').waitFor();
      await page.locator('#dark-mark-kind').selectOption(kind);
      await page.locator('#dark-mark-piece').selectOption(piece);
      await page.locator('#dark-mark-submit').click();
      await page.locator('#dark-mark-dialog').waitFor({state:'hidden'});
    };

    await page.goto(url);
    await node(5).waitFor();
    assert.equal(await page.locator('#jgs-import').textContent(),'导入军棋棋谱 .JGS');
    await page.locator('#dark-setup-toggle').click();
    await page.locator('#palette [data-piece="师长"]').click();
    await node(5).click();
    await page.locator('#palette [data-piece="工兵"]').click();
    await node(4).click();
    await seat(1).click();
    await node(7).click();
    await page.locator('#accept').check();
    await page.locator('#dark-setup-start').click();
    await page.locator('#dark-panel').waitFor();
    assert.ok((await state()).dark.recording);
    assert.equal((await state()).pieces.find(piece => piece.node === 7).piece,null);
    assert.equal(await page.locator('#view-open').isDisabled(),true);
    assert.equal(await page.locator('#save').isDisabled(),true);
    const scorePanel = page.locator('#position-evaluation[data-phase="ready"]');
    const score = async () => {
      await scorePanel.waitFor();
      return Number(await page.locator('#position-meter').getAttribute('aria-valuenow'));
    };
    const unmarkedScore = await score();
    assert.match(await scorePanel.textContent(), /四暗估算.*32 个样本/);
    const divisionAttack = report => report.candidates.find(row => row.action.from === 5 && row.action.to === 7);
    const unmarked = divisionAttack(await analyze());
    assert.ok(unmarked);
    assert.ok(unmarked.mover_lost_fraction < 1);

    await mark(7,'beat','师长');
    assert.equal(await node(7).locator('.piece-annotation-mark').textContent(),'标');
    assert.equal((await state()).dark.marks[0].piece,'师长');
    const markedScore = await score();
    assert.ok(markedScore < unmarkedScore,[markedScore,unmarkedScore]);
    if (process.env.VPLAY_POSITION_SCREENSHOT) {
      await page.locator('#position-detail summary').click();
      await page.screenshot({path:process.env.VPLAY_POSITION_SCREENSHOT});
      await page.locator('#position-detail summary').click();
    }
    const marked = divisionAttack(await analyze());
    assert.equal(marked.mover_lost_fraction,1);
    assert.equal(marked.loss_fraction,1);
    assert.ok(marked.score < unmarked.score);
    const risky = page.locator('[data-dark-candidate="5:7"]');
    if (!(await risky.isVisible())) await page.locator('#dark-other summary').click();
    await risky.click();
    assert.match(await risky.locator('..').textContent(),/走子阵亡 100%/);
    assert.equal(await node(5).evaluate(el=>el.classList.contains('dark-source')),true);
    assert.equal(await score(),markedScore);

    await page.locator('#dark-reply').selectOption('all_enemies');
    assert.equal((await analyze()).reply_scope,'all_enemies');
    assert.match(await page.locator('#dark-status').textContent(), /任一对手的一次最强反击/);
    await page.locator('#dark-reply').selectOption('');

    await page.locator('#dark-record').click();
    await node(7).click();
    await node(5).click();
    await page.locator('#dark-battle-dialog [data-dark-battle="attacker_wins"]').click();
    await cursor('1 / 1');
    await node(5).click();
    await node(6).click();
    await cursor('2 / 2');
    assert.deepEqual((await state()).dark.inferred[0].pieces,['司令','军长']);
    assert.match(await node(6).getAttribute('aria-label'),/曾吃掉师长并存活/);
    await page.locator('#first').click();
    await cursor('0 / 2');
    assert.equal((await state()).dark.inferred.length,0);
    assert.equal(await score(),markedScore);
    await page.locator('#last').click();
    await cursor('2 / 2');
    await page.locator('#dark-new').click();
    await page.locator('#dark-setup-perspective').selectOption('2');
    await message('西方');
    await page.locator('#dark-setup-toggle').click();
    await page.locator('#dark-panel').waitFor();
    assert.equal((await state()).dark.perspective,0);
    assert.equal((await state()).cursor,2);

    if (jgs) {
      const originalHash = sha256(await readFile(jgs));
      await page.locator('#jgs-file').setInputFiles(jgs);
      await message(`已导入 ${basename(jgs)}`);
      await page.locator('#jgs-source').waitFor();
      let position = await state();
      assert.equal(position.jgs.decoded_moves,344);
      assert.equal(position.jgs.total_records,348);
      assert.equal(position.jgs.stop_reason,null);
      assert.equal(position.pieces.length,100);
      assert.equal(position.pieces.filter(piece=>piece.piece!=null).length,25);
      assert.equal(await page.locator('#dark-record').isVisible(),false);
      await jumpTo(23);
      const beforeJgsMark = await score();
      await jumpTo(24);
      const token = (await state()).dark.inferred.find(item => item.node === 44);
      assert.ok(token.pieces.includes('军长'));
      await mark(44,'exact','军长');
      await jumpTo(28);
      assert.equal((await state()).dark.marks.find(item=>item.token_id===token.token_id).node,61);
      assert.match(await node(61).getAttribute('aria-label'),/标记为军长/);
      await jumpTo(23);
      assert.equal((await state()).dark.marks.length,0);
      assert.equal(await score(),beforeJgsMark);
      await jumpTo(28);
      await node(61).click();
      await page.locator('#dark-mark-dialog').waitFor();
      await page.locator('#dark-mark-clear').click();
      await page.locator('#dark-mark-dialog').waitFor({state:'hidden'});
      assert.equal((await state()).dark.marks.length,0);
      if (process.env.VPLAY_DARK_SCREENSHOT) {
        await node(61).click();
        await page.locator('#dark-mark-dialog').waitFor();
        await page.screenshot({path:process.env.VPLAY_DARK_SCREENSHOT});
        await page.locator('#dark-mark-close').click();
      }
      await page.locator('#view-open').click();
      await page.locator('#analysis-panel').waitFor();
      assert.ok((await state()).pieces.every(piece=>piece.piece!=null));
      await scorePanel.waitFor();
      assert.match(await page.locator('#position-note').textContent(), /明牌评估/);
      await page.locator('#first').click();
      await cursor('0 / 344');
      await page.locator('#view-dark').click();
      await page.locator('#dark-panel').waitFor();
      await seat(1).click();
      await page.locator('#dark-perspective').filter({hasText:'北方'}).waitFor();
      position = await state();
      assert.ok(position.pieces.every(piece=>(piece.seat===1)===(piece.piece!=null)));
      await page.locator('#last').click();
      await cursor('344 / 344');
      assert.ok((await state()).defeated[1]);
      assert.equal(sha256(await readFile(jgs)),originalHash);

      await page.locator('#jgs-file').setInputFiles({
        name:'invalid.jgs', mimeType:'application/octet-stream', buffer:Buffer.from([1,2,3]),
      });
      await page.locator('#message.error').waitFor();
      assert.equal((await state()).jgs.name,basename(jgs));
      assert.equal((await state()).cursor,344);
    }
    assert.deepEqual(errors,[]);
    console.log(`Edge four-dark acceptance passed: manual setup, marked mover loss ${unmarked.mover_lost_fraction} -> ${marked.mover_lost_fraction}, recorded battle and moving badge, fresh manual setup${jgs?', actual 344-move JGS, projection, seek, mark clearance, and invalid import isolation':''}.`);
  } finally {
    if (browser) await browser.close();
    server.kill();
  }
}

main().catch(error=>{console.error(error);process.exitCode=1;});
