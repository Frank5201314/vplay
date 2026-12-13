const assert=require('node:assert/strict'),fs=require('node:fs');
const R=require('../web/player-board.js');
const layout=JSON.parse(fs.readFileSync('data/board-layout.json','utf8'));
// Real source arc endpoints; Rust validates full edge coverage in drawing tests.
const b=JSON.parse(fs.readFileSync('data/board.json','utf8')),arc=b.nodes.flatMap(n=>n.rails.filter(e=>e.arc&&n.id<e.to).map(e=>({from:n.id,to:e.to,arc:true,source_edges:[[n.id,e.to]],control_point:[496,496]})));
const drawing={roads:[],rails:arc};
const svg=R.boardSvg(layout,drawing,[],null,[],null);
assert.equal((svg.match(/data-node-id=/g)||[]).length,129);
assert.equal((svg.match(/data-region="center"/g)||[]).length,9);
assert.equal((svg.match(/class="arc-edge"/g)||[]).length,4);
assert.equal((svg.match(/<circle class="camp-node"/g)||[]).length,20);
const p=layout.positions[0];
assert.throws(()=>R.boardSvg(layout,drawing,[{node:37,seat:0,piece:'司令'}],null,[],null),/不可显示/);
assert.throws(()=>R.boardSvg(layout,drawing,[{node:p.node_id,seat:0,piece:'军长'},{node:p.node_id,seat:1,piece:'排长'}],null,[],null),/重叠/);
const piece={node:p.node_id,seat:0,piece:'军长'};
assert.match(R.boardSvg(layout,drawing,[piece],null,[],null),/class="piece seat-0"/);
const configured=R.boardSvg(layout,drawing,[piece],null,[],null,[
  {id:0,key:'east',name:'东侧 <测试>',color:'#123abc'}
]);
assert.match(configured,/class="piece" fill="#123abc"/);
assert.match(configured,/class="territory-label"[^>]+>东侧 &lt;测试&gt;<\/text>/);
assert.match(configured,/aria-label="[^"]* 东侧 &lt;测试&gt; 军长"/);
const unknown={node:p.node_id,seat:1,piece:null};
const hidden=R.boardSvg(layout,drawing,[unknown],null,[],null);
assert.match(hidden,/aria-label="[^"]*暗子"/);
assert.match(hidden,/class="piece-label"[^>]*>暗<\/text>/);
assert.doesNotMatch(hidden,/>null</);
const marked=R.boardSvg(layout,drawing,[{...unknown,darkAnnotation:{label:'曾吃掉师长并存活',kind:'mark'}}],null,[],null);
assert.match(marked,/aria-label="[^"]*曾吃掉师长并存活"/);
assert.match(marked,/class="piece-annotation-mark"[^>]*>标<\/text>/);
const inferred=R.boardSvg(layout,drawing,[{...unknown,darkAnnotation:{label:'由战况推知：司令、军长',kind:'inferred'}}],null,[],null);
assert.match(inferred,/class="piece-annotation-inferred"[^>]*>迹<\/text>/);
console.log('129-position renderer checks passed; hidden/overlapping pieces are rejected');
