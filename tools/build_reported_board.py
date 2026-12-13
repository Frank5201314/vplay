#!/usr/bin/env python3
"""Build the user-approved 100 straight-edge + 4 arc topology and provenance.

Geometry is interpreted only here, from the supplied report/reference. Runtime
move generation reads explicit edges, through pairs and turn classifications.
"""
import argparse
import collections
import hashlib
import json
from pathlib import Path
from audit_jgs_materials import audit_topology,edge,report_candidate,slot_xy

# The four supplied arc edges, with their outer-boundary continuation ports.
ARC_ROUTES = [
    ((4,6),(5,6),(6,5),(6,4)),
    ((10,4),(10,5),(11,6),(12,6)),
    ((4,10),(5,10),(6,11),(6,12)),
    ((10,12),(10,11),(11,10),(12,10)),
]

def build(materials):
    base=report_candidate();audit=audit_topology(materials)
    rail_vertices={p for e in base['rails'] for p in e}
    rails={edge((x,y),q) for x,y in rail_vertices for q in [(x+1,y),(x,y+1)] if q in rail_vertices}
    assert len(rails)==100
    arcs={edge(route[1],route[2]) for route in ARC_ROUTES}
    rails |= arcs
    arc_through=set()
    for outer_a,a,b,outer_b in ARC_ROUTES:
        arc_through.update([(a,outer_a,b),(a,b,outer_a),(b,a,outer_b),(b,outer_b,a)])
    points=sorted(base['nodes'],key=lambda p:(p[1],p[0]));ids={p:i for i,p in enumerate(points)}
    mapping={slot_xy(z,slot):(seat,slot) for seat,z in enumerate('RTLB') for slot in range(30)}
    neighbors=collections.defaultdict(list);roads=collections.defaultdict(list)
    for a,b in rails:neighbors[a].append(b);neighbors[b].append(a)
    for a,b in base['roads']:roads[a].append(b);roads[b].append(a)
    nodes=[];through_evidence=[]
    for point in points:
        seat,slot=mapping.get(point,(None,None))
        kind='camp' if point in base['camps'] else 'headquarters' if slot in [26,28] else 'station'
        through=[];turns=[]
        for before in sorted(neighbors[point]):
            for after in sorted(neighbors[point]):
                if before==after:continue
                incident_arc=edge(before,point) in arcs or edge(point,after) in arcs
                straight=not incident_arc and (before[0]==point[0]==after[0] or before[1]==point[1]==after[1])
                is_arc_continuation=(point,before,after) in arc_through
                if straight or is_arc_continuation:
                    pair=[ids[before],ids[after]];through.append(pair)
                    through_evidence.append({'node':ids[point],'from':pair[0],'to':pair[1],
                        'is_turn':False,'uses_explicit_arc':is_arc_continuation,
                        'source':'user_ruling_derived' if is_arc_continuation else 'report_only',
                        'basis':'ARC_RULING.md outer-boundary continuation' if is_arc_continuation else 'report v2 §3 straight line'})
        nodes.append({'id':ids[point],'x':point[0],'y':point[1],'kind':kind,'seat':seat,'layout_slot':slot,
                      'roads':sorted(ids[p] for p in roads[point]),'rails':[{'to':ids[p],'arc':edge(point,p) in arcs} for p in sorted(neighbors[point])],
                      'rail_through':through,'rail_turns':turns})
    edges={(item['kind'],edge(*item['endpoints'])):item for item in audit['edge_evidence']}
    edge_evidence=[]
    for kind,collection in [('roads',base['roads']),('rails',rails)]:
        for pair in sorted(collection):
            observed=edges.get((kind,pair),{}).get('direct_endpoint_records',[])
            is_arc=kind=='rails' and pair in arcs
            extra=kind=='rails' and pair not in base['rails'] and not is_arc
            edge_evidence.append({'kind':kind,'from':ids[pair[0]],'to':ids[pair[1]],'coordinates':pair,
                'source':'user_ruling' if is_arc else 'reference_only' if extra else 'sample_endpoint_compatible' if observed else 'report_only',
                'witnesses':observed,'caveat':'endpoint compatibility is not independent proof of travel mode/path'})
    hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in materials.iterdir() if p.is_file() and p.suffix in ['.md','.py','.jgs']}
    evidence={'schema_version':1,'authorization':'2026-11-08 user retained 100 rail edges and supplied four additional explicit arcs; ordinary right-angle turns are forbidden',
              'input_sha256':hashes,'nodes':145,'road_edges':len(base['roads']),'rail_edges':len(rails),'arc_edges':len(arcs),'junctions':20,
              'canonical_seats':{'R':0,'T':1,'L':2,'B':3},
              'mapping_caveat':'canonical unmirrored slots; each replay must resolve raw-seat rotation and mirrors separately',
              'edges':edge_evidence,'rail_through':through_evidence,'walk_only_audit_gate_passed':audit['gate_passed']}
    return {'schema_version':2,'synthetic':False,'nodes':nodes},evidence

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--materials',type=Path,default=Path('materials/jgs-v2'))
    parser.add_argument('--output',type=Path,default=Path('data/board.json'))
    args=parser.parse_args();board,evidence=build(args.materials)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(board,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    args.output.with_suffix('.evidence.json').write_text(json.dumps(evidence,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({key:evidence[key] for key in ['nodes','road_edges','rail_edges','junctions']}))

if __name__=='__main__':main()
