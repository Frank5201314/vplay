#!/usr/bin/env python3
"""Audit raw JGS inputs and necessary topology evidence; never install a board.

The report-derived graph is a hypothesis used to count coverage. Compatible
rail paths are not observations of the actual path, identity or occupancy.
This tool does not decode b1/f5 meanings or replace the Rust replay importer.
"""
import argparse
import collections
import hashlib
import json
from pathlib import Path
import struct

START = 0x19C
CAMP_SLOTS = {6, 8, 12, 16, 18}
JUNCTIONS = {(6,6),(10,6),(6,10),(10,10),(8,6),(8,10),(6,8),(10,8),
             (6,5),(10,5),(6,11),(10,11),(5,6),(5,10),(11,6),(11,10),
             (8,5),(8,11),(5,8),(11,8)}

def parse_records(raw):
    if len(raw) < 20:
        raise ValueError('truncated header')
    if raw[:10] != b'QQGame JQS':
        raise ValueError('invalid magic')
    size = struct.unpack_from('<H', raw, 0x12)[0]
    if size != len(raw) - 24:
        raise ValueError(f'size field {size} != file length - 24 ({len(raw)-24})')
    if len(raw) < START + 8:
        raise ValueError('truncated record area')
    if (len(raw) - START - 8) % 10:
        raise ValueError('record area is not a multiple of 10 bytes')
    # Only replay1 has a zero footer; other observed footers are opaque bytes.
    records=[]
    move_index=0
    for index,offset in enumerate(range(START,len(raw)-8,10)):
        record=raw[offset:offset+10]
        if record[0] not in (0x5f,0xf5):
            raise ValueError(f'unknown record type at 0x{offset:x}: {record[0]:02x}')
        item={'record_index':index,'offset':offset,'raw_hex':record.hex(),'type':f'{record[0]:02x}',
              'payload_hex':record[1:6].hex(),'extra_hex':record[6:10].hex()}
        if record[0]==0x5f:
            item.update(move_index=move_index,b1_raw=record[1],from_xy=list(record[2:4]),to_xy=list(record[4:6]))
            move_index+=1
        records.append(item)
    return {'bytes':len(raw),'sha256':hashlib.sha256(raw).hexdigest(),'size_field_u16le_0x12':size,
            'header_10_20_hex':raw[10:20].hex(),'section_header_hex':raw[372:START].hex(),
            'moves':move_index,'events':len(records)-move_index,'records':records,'trailer_hex':raw[-8:].hex()}

def zone(point):
    x,y=point
    if 6<=x<=10 and 0<=y<=5:return 'T'
    if 6<=x<=10 and 11<=y<=16:return 'B'
    if 0<=x<=5 and 6<=y<=10:return 'L'
    if 11<=x<=16 and 6<=y<=10:return 'R'
    if 7<=x<=9 and 7<=y<=9:return 'C'
    return None

def slot_xy(z,slot,mirror=False):
    row,col=divmod(slot,5)
    if mirror:col=4-col
    return {'T':(6+col,5-row),'B':(6+col,11+row),'L':(5-row,6+col),'R':(11+row,6+col)}[z]

def edge(a,b):return tuple(sorted((tuple(a),tuple(b))))

def report_candidate():
    """Only the submitted report's formulas, not independently confirmed facts."""
    nodes={(x,y) for y in range(17) for x in range(17) if zone((x,y)) is not None or
           (6<=x<=10 and y in (6,10)) or (x in (6,10) and 6<=y<=10)}
    camps={slot_xy(z,s) for z in 'RTLB' for s in CAMP_SLOTS}
    roads=set()
    for x,y in nodes:
        for dx,dy in [(1,0),(0,1),(1,1),(-1,1)]:
            to=(x+dx,y+dy)
            if to in nodes and (dx==0 or dy==0 or (x,y) in camps or to in camps):roads.add(edge((x,y),to))
    for a,b in [((5,6),(6,5)),((10,5),(11,6)),((5,10),(6,11)),((10,11),(11,10))]:roads.add(edge(a,b))
    lines=[]
    for y in [6,10]:lines.append([(x,y) for x in range(17)])
    for x in [6,10]:lines.append([(x,y) for y in range(17)])
    lines.extend([[(x,8) for x in range(5,12)],[(8,y) for y in range(5,12)]])
    for y in [5,11]:lines.append([(x,y) for x in range(6,11)])
    for x in [5,11]:lines.append([(x,y) for y in range(6,11)])
    rails={edge(a,b) for line in lines for a,b in zip(line,line[1:])}
    return {'nodes':nodes,'roads':roads,'rails':rails,'junctions':JUNCTIONS,'camps':camps}

def segment(a,b,rails):
    if a==b:return []
    if (a[0]==b[0])==(a[1]==b[1]):return None
    dx=(b[0]>a[0])-(b[0]<a[0]);dy=(b[1]>a[1])-(b[1]<a[1])
    points=[(a[0]+i*dx,a[1]+i*dy) for i in range(abs(b[0]-a[0])+abs(b[1]-a[1])+1)]
    edges=[edge(p,q) for p,q in zip(points,points[1:])]
    return edges if all(e in rails for e in edges) else None

def path_hypotheses(a,b,candidate):
    paths=[]
    straight=segment(a,b,candidate['rails'])
    if straight:paths.append(straight)
    for j in sorted(candidate['junctions']):
        if j in (a,b):continue
        first=segment(a,j,candidate['rails']);second=segment(j,b,candidate['rails'])
        if first and second and (a[0]==j[0])!=(j[0]==b[0]):paths.append(first+second)
    return paths

def audit_topology(materials):
    candidate=report_candidate()
    witnesses=collections.defaultdict(list)
    rail_hypotheses=collections.defaultdict(list)
    observed=set();outside=[];samples={}
    for name in ['replay1','replay2','replay3']:
        parsed=parse_records((materials/f'{name}.jgs').read_bytes())
        samples[name]={key:value for key,value in parsed.items() if key!='records'}
        for record in parsed['records']:
            if record['type']!='5f':continue
            a=tuple(record['from_xy']);b=tuple(record['to_xy']);observed.update([a,b])
            ref={'sample':name,'sample_sha256':parsed['sha256'],'record_index':record['record_index'],
                 'move_index':record['move_index'],'offset':record['offset'],'raw_hex':record['raw_hex']}
            witnesses[edge(a,b)].append(ref)
            if a not in candidate['nodes'] or b not in candidate['nodes']:outside.append(ref)
            for path in path_hypotheses(a,b,candidate):
                for e in path:rail_hypotheses[e].append(ref)
    missing_roads=sorted(e for e in candidate['roads'] if not witnesses[e])
    missing_road_only=[e for e in missing_roads if e not in candidate['rails']]
    rail_vertices={p for e in candidate['rails'] for p in e}
    naive_rails={edge((x,y),to) for x,y in rail_vertices for to in [(x+1,y),(x,y+1)] if to in rail_vertices}
    evidence=[]
    for kind in ['roads','rails']:
        for e in sorted(candidate[kind]):
            evidence.append({'kind':kind,'endpoints':e,'direct_endpoint_records':witnesses[e],
                             'rail_path_hypotheses_ignoring_occupancy_identity':rail_hypotheses[e] if kind=='rails' else []})
    return {'status':'hypothesis_audit_not_an_authoritative_board',
            'gate_scope':'necessary direct walk evidence for road-only edges; not sufficient proof of the full graph',
            'gate_passed':not missing_road_only,'samples':samples,
            'candidate_node_count':len(candidate['nodes']),'candidate_road_edges':len(candidate['roads']),
            'candidate_rail_edges':len(candidate['rails']),'candidate_junctions':len(candidate['junctions']),
            'observed_endpoint_nodes':len(observed & candidate['nodes']),
            'unobserved_node_count':len(candidate['nodes']-observed),
            'unobserved_endpoint_coordinates':sorted(candidate['nodes']-observed),
            'roads_without_direct_endpoint_witness':len(missing_roads),
            'road_only_edges_without_walk_witness':len(missing_road_only),
            'missing_road_only_edges':missing_road_only,
            'rail_edges_without_even_one_bend_hypothesis':sum(not rail_hypotheses[e] for e in candidate['rails']),
            'reference_node_membership_rail_bridges_not_on_declared_lines':sorted(naive_rails-candidate['rails']),
            'outside_candidate_records':outside,'edge_evidence':evidence}

def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--materials',type=Path,default=Path('materials/jgs-v2'))
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--require-complete-evidence',action='store_true')
    args=parser.parse_args(argv)
    try:result=audit_topology(args.materials)
    except (OSError,ValueError) as error:parser.exit(2,f'material audit: {error}\n')
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    summary={key:value for key,value in result.items() if key not in {'samples','edge_evidence','missing_road_only_edges','unobserved_endpoint_coordinates','outside_candidate_records'}}
    print(json.dumps(summary,ensure_ascii=False))
    return 1 if args.require_complete_evidence and not result['gate_passed'] else 0

if __name__=='__main__':raise SystemExit(main())
