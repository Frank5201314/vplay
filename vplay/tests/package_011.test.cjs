const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..'),dir=process.env.VPLAY_PACKAGE_DIR||path.join(root,'outputs/00_当前版本/portable');
for(const name of ['junqi-play.exe','启动V-Play.cmd','使用说明.txt','验收报告.md','data/board.json','data/board-layout.json','data/vplay-release-status.json','示例/完整示例布阵.json'])assert.ok(fs.statSync(path.join(dir,name)).size>0,name);
for(const name of ['board.json','board-layout.json'])assert.deepEqual(fs.readFileSync(path.join(dir,'data',name)),fs.readFileSync(path.join(root,'data',name)));
const layout=JSON.parse(fs.readFileSync(path.join(dir,'data/board-layout.json'),'utf8'));assert.equal(layout.positions.length,129);assert.equal(layout.internal_nodes.length,16);assert.equal(layout.rear_rail_correction.road_only_edges.length,8);assert.equal(layout.rear_rail_correction.promoted_road_edges.length,16);
const example=JSON.parse(fs.readFileSync(path.join(dir,'示例/完整示例布阵.json'),'utf8'));assert.equal(example.initial_pieces.length,100);
if(process.env.VPLAY_PUBLISHED==='1'){const zips=fs.readdirSync(path.join(root,'outputs/00_当前版本')).filter(n=>n.endsWith('.zip'));assert.deepEqual(zips,['junqi-vplay-0.1.1-windows.zip']);}
console.log('0.1.1 portable package: sidecars, source integrity and 129/145 inventory passed'+(process.env.VPLAY_PUBLISHED==='1'?'; unique published ZIP verified':'; staged files only'));
