/* Drawing adapted from debug_viewer/view-model.js at 155d732.
 * Only uses board.json adjacency. No movement or battle rules in this module. */
(function(root,factory){const api=factory();if(typeof module==='object')module.exports=api;else root.PlayView=api;})(globalThis,function(){
  'use strict';
  const esc=s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
  function boardSvg(board,pieces,selected,targets,last){
    const nodes=new Map(board.nodes.map(n=>[n.id,n])),occupied=new Map(pieces.map(p=>[p.node,p]));
    const xy=n=>[34+n.x*32,34+n.y*32],key=(a,b)=>a<b?`${a}:${b}`:`${b}:${a}`;
    const roads=new Set(),rails=new Map(),dest=new Set(targets);
    for(const n of nodes.values()){
      for(const to of n.roads)roads.add(key(n.id,to));
      for(const e of n.rails)rails.set(key(n.id,e.to),e.arc);
    }
    const line=(a,b,arc)=>{
      const A=nodes.get(a),B=nodes.get(b);if(!A||!B)throw Error('棋盘边端点缺失');
      const [x,y]=xy(A),[u,v]=xy(B);
      if(!arc)return `M${x},${y} L${u},${v}`;
      const through=A.rail_through.find(t=>t.includes(B.id));
      const outer=through?nodes.get(through.find(t=>t!==B.id)):null;
      const control=outer&&outer.x===A.x?[x,v]:[u,y];
      return `M${x},${y} Q${control[0]},${control[1]} ${u},${v}`;
    };
    let s='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 580 580" aria-label="四国军棋145点实验棋盘">';
    for(let i=0;i<=16;i++)s+=`<text class="axis" x="${34+i*32}" y="16">${i}</text><text class="axis" x="12" y="${38+i*32}">${i}</text>`;
    s+='<g class="roads">';for(const e of roads){const [a,b]=e.split(':').map(Number);s+=`<path class="road-edge" d="${line(a,b,false)}"/>`;}
    s+='</g><g class="rails">';for(const [e,arc] of rails){const [a,b]=e.split(':').map(Number),d=line(a,b,arc);s+=`<g data-rail-edge="${e}"><path class="${arc?'arc-edge':'rail-edge'}" d="${d}"/><path class="rail-ties" d="${d}"/><path class="rail-gauge" d="${d}"/></g>`;}s+='</g>';
    for(const n of nodes.values()){
      const [x,y]=xy(n),p=occupied.get(n.id),label=`节点${n.id} (${n.x},${n.y}) ${p?`座位${p.seat} ${p.piece}`:'空位'}`;
      s+=`<g class="node ${selected===n.id?'selected':''} ${dest.has(n.id)?'legal':''}" data-node-id="${n.id}" role="button" tabindex="0" aria-label="${esc(label)}"><title>${esc(label)} · ${n.kind}</title>`;
      if(last&&(last.from===n.id||last.to===n.id))s+=`<circle class="last-ring" cx="${x}" cy="${y}" r="15"/>`;
      if(n.kind==='camp')s+=`<circle class="camp-node" cx="${x}" cy="${y}" r="9.5"/>`;
      else if(n.kind==='headquarters')s+=`<rect class="hq-node" x="${x-9}" y="${y-7}" width="18" height="14" rx="3"/>`;
      else s+=`<circle class="station-node" cx="${x}" cy="${y}" r="${n.seat===null?4.5:3.5}"/>`;
      if(dest.has(n.id))s+=`<circle class="legal-ring" cx="${x}" cy="${y}" r="13.5"/>`;
      if(p){const angle=n.seat===2?90:n.seat===0?-90:0;s+=`<g class="piece-card" transform="rotate(${angle} ${x} ${y})"><rect class="piece seat-${p.seat}" x="${x-13}" y="${y-10}" width="26" height="20" rx="3"/><text class="piece-label" x="${x}" y="${y+3.5}">${esc(p.piece)}</text></g>`;}
      if(selected===n.id)s+=`<rect class="select-ring" x="${x-16}" y="${y-14}" width="32" height="28" rx="7"/>`;
      s+=`<circle class="hit" cx="${x}" cy="${y}" r="14"/></g>`;
    }
    return s+'</svg>';
  }
  return {boardSvg,esc};
});
