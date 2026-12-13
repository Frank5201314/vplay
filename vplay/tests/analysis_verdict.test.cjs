'use strict';
// 复盘错因归类：只用引擎报告里真实存在的字段，判定必须可复算。
const assert=require('node:assert/strict');
const A=require('../web/analysis.js');

const candidate=(from,to,score,gain,loss)=>({
  action:{seat:0,from,to,kind:'road',path:[from,to]},
  score,
  breakdown:{material:0,rail_mobility:0,cooperation:0,camps:0,total:score},
  immediate_gain:gain,
  counter_capture:{searched_enemy_reply:loss>0,loss},
  pv:[]
});
const scored=(report,from,to,rank,count,gap)=>({status:'scored',move:{seat:0,from,to},rank,count,gap,depth:report.completed_depth});

// F02 的实测数据：师长吃排长 +130，军长反吃师长 −600，该着法落到最后一名。
const f02={
  completed_depth:1,
  candidates:[candidate(5,36,-681,0,0),candidate(5,104,-681,0,0),candidate(5,70,-689,0,0)],
  root_scores:[candidate(5,36,-681,0,0),candidate(5,104,-681,0,0),candidate(5,70,-689,0,0),
    candidate(5,7,-1174,130,600)]
};
const bait=A.verdictOf(f02,scored(f02,5,7,4,4,493));
assert.equal(bait.code,'recaptured');
assert.equal(bait.label,'贪吃被反吃');
assert.equal(bait.severity,'bad');
assert.match(bait.tags[0].note,/吃子 \+130/);
assert.match(bait.tags[0].note,/会被反吃 −600/);
assert.equal(bait.rank,4);
assert.equal(bait.gap,493);

// 与最佳同分：判定为最佳，不编造错因。
const best=A.verdictOf(f02,scored(f02,5,36,1,4,0));
assert.equal(best.code,'best');
assert.equal(best.label,'最佳');
assert.equal(best.severity,'best');
assert.equal(best.tags.length,0);

// 自己送子：实战着法本身损失子力。
const sacrifice={completed_depth:1,
  candidates:[candidate(9,12,-200,0,0),candidate(3,4,-700,-500,0)],
  root_scores:[candidate(9,12,-200,0,0),candidate(3,4,-700,-500,0)]};
const lost=A.verdictOf(sacrifice,scored(sacrifice,3,4,2,2,500));
assert.equal(lost.code,'loses_piece');
assert.equal(lost.label,'无谓送子');
assert.match(lost.tags[0].note,/损失 500 点子力/);

// 漏吃子：最佳走法能吃，实战没有吃。
const missed={completed_depth:1,
  candidates:[candidate(5,9,-100,600,0),candidate(5,10,-160,0,0)],
  root_scores:[candidate(5,9,-100,600,0),candidate(5,10,-160,0,0)]};
const miss=A.verdictOf(missed,scored(missed,5,10,2,2,60));
assert.equal(miss.code,'missed_capture');
assert.equal(miss.label,'漏吃子');
assert.match(miss.tags[0].note,/可以吃 \+600/);

// 没有吃子也没有损失：只是次优，不硬套战术名词。
const quiet={completed_depth:1,
  candidates:[candidate(5,9,-100,0,0),candidate(5,10,-160,0,0)],
  root_scores:[candidate(5,9,-100,0,0),candidate(5,10,-160,0,0)]};
const worse=A.verdictOf(quiet,scored(quiet,5,10,2,2,60));
assert.equal(worse.code,'worse');
assert.equal(worse.label,'次优选择');
assert.equal(worse.severity,'warn');
assert.match(worse.tags[0].note,/低 60 分/);

// 深度 4 时主变化不再包含反吃（loss=0），但对方最强的一手仍能反吃 600：
// 判定必须仍然是「贪吃被反吃」，不能因为主变化变了就丢掉风险。
const deepBait={...f02.root_scores[3],counter_capture:{searched_enemy_reply:true,loss:0,best_loss:600}};
const deep={completed_depth:4,
  candidates:[candidate(5,36,-1209,0,0),candidate(5,10,-1209,0,0),candidate(5,11,-1209,0,0)],
  root_scores:[candidate(5,36,-1209,0,0),candidate(5,10,-1209,0,0),candidate(5,11,-1209,0,0),deepBait]};
const deepVerdict=A.verdictOf(deep,scored(deep,5,7,10,21,19));
assert.equal(deepVerdict.code,'recaptured');
assert.equal(deepVerdict.label,'贪吃被反吃');
assert.match(deepVerdict.tags[0].note,/会被反吃 −600/);

// 没有可比较的着法时不编判定。
assert.equal(A.verdictOf(f02,{status:'ready',move:{seat:0,from:5,to:7}}),null);
assert.equal(A.verdictOf(f02,scored(f02,5,77,1,4,0)),null);

console.log('analysis_verdict.test.cjs 通过');
