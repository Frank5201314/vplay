#!/usr/bin/env python3
"""Check the identity-free prefix before the first battle/system event.

Every non-camp setup slot is occupied regardless of rotation or column mirror.
Before the first occupied target, no battle outcome is needed to reconstruct
occupancy. Engineer reachability is an upper bound for ordinary-piece travel.
"""
import argparse
import collections
import json
from pathlib import Path
from audit_jgs_materials import parse_records
from jgs_board import BoardOracle

def audit_prefix(board_path,sample_path):
    oracle=BoardOracle(board_path);parsed=parse_records(sample_path.read_bytes())
    occupied={(n['x'],n['y']):n['seat'] for n in oracle.nodes.values() if n['seat'] is not None and n['kind']!='camp'}
    applied=[]
    for record in parsed['records']:
        if record['type']!='5f':return {'status':'system_event_before_battle','record':record,'applied':applied}
        source=tuple(record['from_xy']);target=tuple(record['to_xy'])
        if source not in occupied:return {'status':'missing_source_in_prefix','record':record,'applied':applied}
        owner=occupied[source]
        if target in occupied:
            possible=target in oracle.road_neighbors(*source)or oracle.rail_path_ok(source,target,occupied,13)
            reached={source};queue=collections.deque([source]);frontier=set()
            while queue:
                current=queue.popleft()
                for e in oracle.nodes[oracle.ids[current]]['rails']:
                    p=oracle.point(e['to'])
                    if p in reached:continue
                    if p in occupied:frontier.add(p);continue
                    reached.add(p);queue.append(p)
            return {'status':'first_battle_path_possible' if possible else 'first_battle_path_impossible',
                'sample':sample_path.name,'sample_sha256':parsed['sha256'],'record':record,
                'source_owner_canonical':owner,'defender_owner_canonical':occupied[target],
                'source':source,'target':target,'maximum_mover_class':'engineer',
                'geometry_possible':possible,'empty_rail_reachable':sorted(reached),
                'engineer_path':oracle.rail_path(source,target,occupied,13),
                'ordinary_path':oracle.rail_path(source,target,occupied,10),
                'blocking_frontier':[{'point':p,'owner_canonical':occupied[p],'same_owner':occupied[p]==owner} for p in sorted(frontier)],
                'applied':applied,'occupied_before_battle':[{'point':p,'owner_canonical':s} for p,s in sorted(occupied.items())]}
        if target not in oracle.road_neighbors(*source)and not oracle.rail_path_ok(source,target,occupied,13):
            return {'status':'empty_target_prefix_path_impossible','record':record,'applied':applied}
        del occupied[source];occupied[target]=owner;applied.append(record)
    return {'status':'no_battle_or_system_event','applied':applied}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--board',type=Path,default=Path('data/board.json'))
    parser.add_argument('--sample',type=Path,default=Path('materials/jgs-v2/replay2.jgs'))
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();result=audit_prefix(args.board,args.sample)
    args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({k:v for k,v in result.items()if k not in ['applied','occupied_before_battle']},ensure_ascii=False))
    return int(result['status'].endswith('impossible'))

if __name__=='__main__':raise SystemExit(main())
