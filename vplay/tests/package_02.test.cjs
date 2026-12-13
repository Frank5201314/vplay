const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

const root = path.resolve(__dirname, '../..');
const current = path.join(root, 'outputs/00_当前版本');
const dir = process.env.VPLAY_PACKAGE_DIR || path.join(current, 'portable');
const read = name => fs.readFileSync(path.join(dir, name));
const readJson = name => JSON.parse(read(name).toString('utf8'));
const sourceJson = name => JSON.parse(fs.readFileSync(path.join(root, name), 'utf8'));

for (const name of [
  'junqi-play.exe', '启动V-Play.cmd', '使用说明.txt', '验收报告.md', '玩家指南.md',
  'data/board.json', 'data/board-layout.json', 'data/vplay-release-status.json',
  'data/analysis-status.json',
]) assert.ok(fs.statSync(path.join(dir, name)).size > 0, name);
assert.equal(read('junqi-play.exe').subarray(0, 2).toString(), 'MZ');
assert.ok(read('启动V-Play.cmd').toString('utf8').includes('%~dp0junqi-play.exe'));

for (const name of ['board.json', 'board-layout.json']) {
  assert.deepEqual(read(`data/${name}`), fs.readFileSync(path.join(root, 'data', name)), name);
}
const board = sourceJson('data/board.json');
const status = readJson('data/analysis-status.json');
assert.equal(status.version, '0.2.0');
assert.equal(status.user_acceptance, 'pending');

const sortedPieces = pieces => [...pieces].sort((a, b) => a.node - b.node);
function checkSave(filename, fixture) {
  const save = readJson(`示例/分析固定局面/${filename}`);
  assert.deepEqual(Object.keys(save).sort(), [
    'format', 'schema_version', 'mode', 'experimental_rules_accepted', 'board', 'rules',
    'initial_pieces', 'actions', 'cursor', 'play_profile',
  ].sort(), filename);
  assert.equal(save.format, 'junqi-vplay', filename);
  assert.equal(save.schema_version, 2, filename);
  assert.equal(save.mode, 'manual_open_test', filename);
  assert.equal(save.experimental_rules_accepted, true, filename);
  assert.equal(save.play_profile, fixture.play_profile, filename);
  assert.deepEqual(save.board, board, filename);
  assert.equal(save.board.synthetic, false, filename);
  assert.equal(typeof save.rules, 'object', filename);
  assert.notEqual(save.rules, null, filename);
  assert.deepEqual(sortedPieces(save.initial_pieces), sortedPieces(fixture.initial_pieces), filename);
  assert.deepEqual(save.actions, [], filename);
  assert.equal(save.cursor, 0, filename);
  return save;
}

for (let n = 1; n <= 10; n++) {
  const id = `f${String(n).padStart(2, '0')}`;
  const contractPath = `tests/fixtures/open-analysis/${id}.json`;
  assert.deepEqual(
    read(`验收材料/固定局面原始契约/${id}.json`),
    fs.readFileSync(path.join(root, contractPath)),
    `${id}: original acceptance contract bytes`,
  );
  checkSave(`${id.toUpperCase()}.json`, sourceJson(contractPath));
}
const performance = checkSave('PERF100.json', sourceJson('tests/fixtures/open-analysis-performance/perf_100_confirmed.json'));
assert.equal(performance.initial_pieces.length, 100);

if (process.env.VPLAY_PUBLISHED === '1') {
  const zips = fs.readdirSync(current).filter(name => name.toLowerCase().endsWith('.zip'));
  assert.deepEqual(zips, ['junqi-vplay-0.2-windows.zip']);
}
console.log('0.2 portable package: executable, sidecars, source bytes, F01-F10 contracts and schema-2 saves, PERF100 passed'
  + (process.env.VPLAY_PUBLISHED === '1' ? '; unique published ZIP verified' : '; staged files only'));
