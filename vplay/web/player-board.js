/* Production drawing only. All connections and source edge chains come from Rust. */
(function(root,factory){const api=factory();if(typeof module==='object')module.exports=api;else root.PlayerBoard=api;})(globalThis,function(){
  'use strict';
  const esc=s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
  const pair=(a,b)=>a<b?`${a}:${b}`:`${b}:${a}`;
  const fallbackSeats=Array.from({length:4},(_,id)=>({id}));
  const seatName=(seats,id)=>seats?.find(s=>s.id===id)?.name??`座位${id}`;
  function boardSvg(layout,drawing,pieces,selected,targets,last,seats){
    if(layout.positions.length!==129)throw Error('缺少完整129位显示配置，拒绝回退');
    const positions=new Map(layout.positions.map(p=>[p.node_id,p])),occupied=new Map(),dest=new Set(targets);
    for(const p of pieces){if(!positions.has(p.node))throw Error('局面含不可显示的路径点或旧扩展点，拒绝隐藏');if(occupied.has(p.node))throw Error('棋子重叠，拒绝显示');occupied.set(p.node,p);}
    const path=edge=>{const a=positions.get(edge.from),b=positions.get(edge.to);if(!a||!b)throw Error('绘图边引用不可落子端点');return edge.control_point?`M${a.x},${a.y} Q${edge.control_point.join(',')} ${b.x},${b.y}`:`M${a.x},${a.y} L${b.x},${b.y}`;};
    const directRail=new Set(drawing.rails.map(e=>pair(e.from,e.to)));
    let s=`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${layout.width} ${layout.height}" role="group" aria-label="四国军棋129位十字棋盘"><rect class="board-ground" x="8" y="8" width="${layout.width-16}" height="${layout.height-16}" rx="22"/>`;
    const central=layout.positions.filter(p=>p.region==='center'),xs=central.map(p=>p.x),ys=central.map(p=>p.y);
    s+=`<rect class="central-field" x="${Math.min(...xs)-31}" y="${Math.min(...ys)-31}" width="${Math.max(...xs)-Math.min(...xs)+62}" height="${Math.max(...ys)-Math.min(...ys)+62}" rx="17"/>`;
    s+='<g class="player-roads">';for(const e of drawing.roads){s+=`<g data-road-edge="${pair(e.from,e.to)}">`;if(!directRail.has(pair(e.from,e.to)))s+=`<path class="road-edge" d="${path(e)}"/>`;s+='</g>';}s+='</g><g class="player-rails">';
    for(const e of drawing.rails){const d=path(e);s+=`<g data-rail-edge="${pair(e.from,e.to)}" data-source-edges="${e.source_edges.map(e=>pair(...e)).join(' ')}"><path class="${e.arc?'arc-edge':'rail-edge'}" d="${d}"/><path class="rail-ties" d="${d}"/><path class="rail-gauge" d="${d}"/></g>`;}s+='</g>';
    const names={top:'上方 · 座位1',right:'右方 · 座位0',bottom:'下方 · 座位3',left:'左方 · 座位2'};
    const regionKeys={top:'north',right:'east',bottom:'south',left:'west'};
    for(const region of ['top','right','bottom','left']){
      const group=layout.positions.filter(p=>p.region===region),xx=group.map(p=>p.x),yy=group.map(p=>p.y);
      let x=(Math.min(...xx)+Math.max(...xx))/2,y=Math.min(...yy)-29;
      if(region==='top'){x=Math.min(...xx)-95;y=Math.min(...yy)+18;}
      if(region==='bottom'){x=Math.max(...xx)+94;y=Math.max(...yy)-8;}
      const name=seats?.find(seat=>seat.key===regionKeys[region])?.name??names[region];
      s+=`<text class="territory-label" x="${x}" y="${y}">${esc(name)}</text>`;
    }
    const kinds={camp:'行营',headquarters:'司令部',station:'兵站',rail_junction:'中央铁路交汇点'};
    for(const n of layout.positions){
      const x=n.x,y=n.y,p=occupied.get(n.node_id),legal=dest.has(n.node_id),attack=legal&&!!p;
      const annotation=p?.darkAnnotation;
      const suffix=annotation?` · ${annotation.label}`:'';
      const label=`节点${n.node_id} ${kinds[n.kind]} ${p?`${seatName(seats,p.seat)} ${p.piece??'暗子'}${suffix}`:'空位'}`;
      s+=`<g class="play-node ${selected===n.node_id?'selected':''} ${legal?'legal':''} ${attack?'attack':''}" data-node-id="${n.node_id}" data-region="${n.region}" role="button" tabindex="0" aria-label="${esc(label)}"><title>${esc(label)}${n.kind==='rail_junction'?'；交点不代表普通棋子可任意转弯':''}</title>`;
      if(last&&(last.from===n.node_id||last.to===n.node_id))s+=`<rect class="last-mark" x="${x-27}" y="${y-25}" width="54" height="50" rx="9"/>`;
      s+=`<g transform="rotate(${n.orientation} ${x} ${y})">`;
      if(n.kind==='camp')s+=`<circle class="camp-node" cx="${x}" cy="${y}" r="20"/>`;
      else if(n.kind==='rail_junction')s+=`<rect class="junction-node" x="${x-14}" y="${y-14}" width="28" height="28" rx="5"/>`;
      else s+=`<rect class="${n.kind==='headquarters'?'headquarters-node':'ordinary-node'}" x="${x-22}" y="${y-15}" width="44" height="30" rx="${n.kind==='headquarters'?7:3}"/>`;
      if(!p&&n.kind==='headquarters')s+=`<text class="hq-label" x="${x}" y="${y+4}">本营</text>`;
      if(p){
        const color=seats?.find(s=>s.id===p.seat)?.color;
        const appearance=/^#[0-9a-f]{6}$/i.test(color)
          ? `class="piece" fill="${color}" stroke="#182a25" stroke-opacity=".25"`
          : `class="piece seat-${p.seat}"`;
        s+=`<g class="piece-card"><rect ${appearance} x="${x-24}" y="${y-17}" width="48" height="34" rx="4"/><text class="piece-label" x="${x}" y="${y+6}">${esc(p.piece??'暗')}</text></g>`;
        if(annotation){
          const mark=annotation.kind==='mark';
          s+=`<circle class="piece-annotation-chip ${mark?'mark':'inferred'}" cx="${x+20}" cy="${y-14}" r="10"/><text class="piece-annotation-${mark?'mark':'inferred'}" x="${x+20}" y="${y-10}">${mark?'标':'迹'}</text>`;
        }
      }
      s+='</g>';
      if(legal)s+=attack?`<rect class="attack-mark" x="${x-27}" y="${y-25}" width="54" height="50" rx="7"/>`:`<circle class="destination-dot" cx="${x}" cy="${y}" r="7"/>`;
      if(selected===n.node_id)s+=`<rect class="selected-mark" x="${x-27}" y="${y-25}" width="54" height="50" rx="7"/>`;
      s+=`<rect class="hit" x="${x-26}" y="${y-25}" width="52" height="50" rx="7"/></g>`;
    }
    return s+'<g class="analysis-suggestion-layer"></g></svg>';
  }
  return {boardSvg,esc,fallbackSeats,seatName};
});
