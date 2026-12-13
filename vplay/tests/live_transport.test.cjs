'use strict';
const assert=require('node:assert/strict');
const {test}=require('node:test');
const {sourceUrl,normalizeFeed,readFeed,createFollower}=require('../web/live.js');

const underlyingSave={format:'junqi-vplay',actions:[{seat:0,from:5,to:7}]};
const wrapped={format:'junqi-vplay-live',live_version:1,game_id:'public-replay',
  sequence:1,active_seat:0,save:underlyingSave};

test('only HTTPS or plain HTTP loopback URLs can be followed',()=>{
  assert.equal(sourceUrl(' https://example.test/game.json#anchor '),'https://example.test/game.json');
  for(const host of ['localhost','127.0.0.1','[::1]']){
    assert.equal(sourceUrl(`http://${host}:8765/game.json`),`http://${host}:8765/game.json`);
  }
  for(const url of ['http://example.test/game.json','http://127.0.0.1.example.test/',
    'file:///tmp/game.json','https://user:secret@example.test/game.json']){
    assert.throws(()=>sourceUrl(url));
  }
});

test('direct saves use action count and leave the active seat unknown',()=>{
  assert.deepEqual(normalizeFeed(underlyingSave),{kind:'save',feed:{...wrapped,active_seat:null}});
  assert.deepEqual(normalizeFeed(wrapped),{kind:'live',feed:wrapped});
  assert.throws(()=>normalizeFeed({...wrapped,active_seat:undefined}),/跟随数据/);
  assert.throws(()=>normalizeFeed({...wrapped,sequence:Number.MAX_SAFE_INTEGER+1}),/跟随数据/);
});

test('transport omits token, credentials and referrer and limits streamed bytes',async()=>{
  const signal=new AbortController().signal;
  const address='https://example.test/game.json';
  const result=await readFeed(address,signal,async(url,options)=>{
    assert.equal(url,address);
    assert.deepEqual(options,{method:'GET',mode:'cors',credentials:'omit',
      referrerPolicy:'no-referrer',redirect:'error',cache:'no-store',signal});
    return new Response(JSON.stringify(wrapped));
  });
  assert.deepEqual(result.feed,wrapped);
  let cancelled=false;
  const large=new ReadableStream({
    start(controller){controller.enqueue(new Uint8Array(4*1024*1024));},
    cancel(){cancelled=true;},
  });
  await assert.rejects(readFeed(address,signal,async()=>new Response(large)),/3.5 MB/);
  assert.equal(cancelled,true);
  await assert.rejects(readFeed(address,signal,async()=>new Response('not JSON')),/有效的 JSON/);
  await assert.rejects(readFeed(address,signal,async()=>new Response('',{status:503})),/HTTP 503/);
});

test('duplicate snapshots are ignored and changing source format requires reconnecting',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const flush=()=>new Promise(setImmediate);
  let current=null,count=0;
  const reading=[normalizeFeed(underlyingSave),normalizeFeed(underlyingSave),normalizeFeed(wrapped)];
  const phases=[];
  const follower=createFollower({
    read:async()=>reading.shift(),
    apply:async feed=>{count+=1;current=feed;},
    detach:async()=>{current=null;},
    current:()=>current,
    notify:(phase,message)=>phases.push({phase,message}),
  });
  follower.start('http://127.0.0.1:8765/game.json');
  t.mock.timers.tick(0);await flush();
  assert.equal(count,1);
  t.mock.timers.tick(2000);await flush();
  assert.equal(count,1);
  assert.equal(phases.at(-1).phase,'synced');
  t.mock.timers.tick(2000);await flush();
  assert.equal(count,1);
  assert.equal(phases.at(-1).phase,'stale');
  assert.match(phases.at(-1).message,/切换棋局或格式/);
  await follower.stop();
  assert.equal(current,null);
});

test('disconnect aborts a pending read without applying it',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  let applied=false,aborted=false;
  const follower=createFollower({
    read:(_,signal)=>new Promise((_,reject)=>signal.addEventListener('abort',()=>{
      aborted=true;
      reject(signal.reason);
    },{once:true})),
    apply:async()=>{applied=true;},
    detach:async()=>assert.fail('no snapshot was applied'),
    current:()=>null,
    notify:()=>{},
  });
  follower.start('http://localhost:8765/game.json');
  t.mock.timers.tick(0);
  await follower.stop();
  assert.equal(aborted,true);
  assert.equal(applied,false);
  assert.equal(follower.polling(),false);
});

test('changed content at the same sequence is checked by the local Rust session',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  const initial=normalizeFeed(underlyingSave);
  const conflict=normalizeFeed({...underlyingSave,actions:[{seat:0,from:5,to:6}]});
  const readings=[initial,conflict,initial];
  let current=null,phase=null,checks=0;
  const follower=createFollower({
    read:async()=>readings.shift(),
    apply:async feed=>{
      checks++;
      if(current)throw Error('快照序号与已接受内容冲突');
      current=feed;
    },
    detach:async()=>{current=null;},
    current:()=>current,
    notify:next=>{phase=next;},
  });
  follower.start('http://127.0.0.1:8765/game.json');
  t.mock.timers.tick(0);await new Promise(setImmediate);
  t.mock.timers.tick(2000);await new Promise(setImmediate);
  assert.equal(checks,2);
  assert.equal(phase,'stale');
  assert.deepEqual(current,initial.feed);
  t.mock.timers.tick(5000);await new Promise(setImmediate);
  assert.equal(phase,'synced');
  assert.equal(checks,2);
  await follower.stop();
});


test('published four-seat cycles are validated and normalized across starting seats',()=>{
  const feed=normalizeFeed({...wrapped,turn_order:[2,3,0,1]}).feed;
  assert.deepEqual(feed.turn_order,[0,1,2,3]);
  for(const invalid of [[0,1,2],[0,0,2,3],[0,1,2,4],['0',1,2,3],{}]){
    assert.throws(()=>normalizeFeed({...wrapped,turn_order:invalid}),/四方行动顺序/);
  }
  assert.equal(Object.hasOwn(normalizeFeed({...wrapped,turn_order:null}).feed,'turn_order'),false);
});

test('user-selected one second refresh keeps the latest accepted feed',async t=>{
  t.mock.timers.enable({apis:['setTimeout']});
  let current=null,reads=0;
  const follower=createFollower({
    read:async()=>{reads++; return normalizeFeed(wrapped);},
    apply:async feed=>{current=feed;},
    detach:async()=>{current=null;},
    current:()=>current,
    notify:()=>{},
  });
  assert.throws(()=>follower.start('http://localhost/game.json',1),/同步间隔/);
  follower.start('http://localhost/game.json',1000);
  t.mock.timers.tick(0);await new Promise(setImmediate);
  assert.equal(reads,1);
  t.mock.timers.tick(999);await new Promise(setImmediate);
  assert.equal(reads,1);
  t.mock.timers.tick(1);await new Promise(setImmediate);
  assert.equal(reads,2);
  assert.deepEqual(current,wrapped);
  await follower.stop();
});
