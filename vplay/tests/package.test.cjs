const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..'),dir=process.env.VPLAY_PACKAGE_DIR||path.join(root,'outputs/00_当前版本/portable');
for(const name of ['junqi-play.exe','启动V-Play.cmd','使用说明.txt','data/board.json'])assert.ok(fs.statSync(path.join(dir,name)).size>0,name);
assert.deepEqual(fs.readFileSync(path.join(dir,'data/board.json')),fs.readFileSync(path.join(root,'data/board.json')));
assert.ok(fs.readFileSync(path.join(dir,'启动V-Play.cmd'),'utf8').includes('%~dp0junqi-play.exe'));
assert.equal(fs.readFileSync(path.join(dir,'junqi-play.exe')).subarray(0,2).toString(),'MZ');
console.log('Portable package: executable, launcher, guide and exact source board passed');
