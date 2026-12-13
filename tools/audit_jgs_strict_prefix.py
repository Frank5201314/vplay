#!/usr/bin/env python3
"""Fail-closed diagnostic of all 64 layout mappings before the first f5.

This is not the finished JGS decoder. It fixes battle outcomes using RULES.md
(equal ranks both die, explicit provisional assumption), never skips illegal
records, and stops at an unresolved system event. No flag-pad meaning is assumed.
"""
import argparse
import itertools
import json
from pathlib import Path
from audit_jgs_materials import parse_records
from jgs_board import BoardOracle
from solve_jgs4_data import resolve_battle

def audit_sample(board_path,sample_path,equal_rank_both_die=True,allow_multiple_arcs=False):
    oracle=BoardOracle(board_path,allow_multiple_arcs);raw=sample_path.read_bytes();parsed=parse_records(raw)
    layouts=[raw[60+88*s:90+88*s] for s in range(4)];candidates=[]
    for rotation in range(4):
        for mirrors in itertools.product([False,True],repeat=4):
            initial={}
            for node in oracle.nodes.values():
                if node['seat'] is None:continue
                zone=node['seat'];row,col=divmod(node['layout_slot'],5)
                slot=row*5+(4-col if mirrors[zone] else col)
                code=layouts[(zone+rotation)%4][slot]
                if code:initial[(node['x'],node['y'])]=(zone,code)
            position=dict(initial);trace=[];error=None
            for record in parsed['records']:
                if record['type']!='5f':
                    error={'reason':'unresolved_system_event','record':record};break
                source=tuple(record['from_xy']);target=tuple(record['to_xy'])
                attacker=position.get(source);defender=position.get(target);reason=None
                if attacker is None:reason='empty_source'
                elif attacker[1] in (2,3):reason='immobile_source'
                elif oracle.nodes[oracle.ids[source]]['kind']=='headquarters':reason='headquarters_source'
                elif defender and attacker[0]%2==defender[0]%2:reason='allied_target'
                elif defender and oracle.is_camp_node(*target):reason='protected_camp'
                elif target not in oracle.road_neighbors(*source) and not oracle.rail_path_ok(source,target,position,attacker[1]):reason='illegal_geometry'
                if reason:
                    error={'reason':reason,'record':record,'attacker':attacker,'defender':defender,
                           'engineer_path':oracle.rail_path(source,target,position,13),
                           'occupied':[{'point':point,'token':token} for point,token in sorted(position.items())]}
                    break
                result='att' if defender is None else resolve_battle(attacker[1],defender[1],equal_rank_both_die)
                trace.append({'record':record,'attacker':attacker,'defender':defender,'result':result})
                del position[source]
                if result=='att':position[target]=attacker
                elif result=='both':del position[target]
            manual_match=None
            if sample_path.name=='replay2.jgs':
                known={14:(10,11),15:(5,10)}
                observed={r['record']['record_index']:(r['attacker'][1],r['defender'][1] if r['defender'] else None) for r in trace if r['record']['record_index'] in known}
                manual_match=observed==known
            candidates.append({'rotation':rotation,'mirrors_RTLB':mirrors,'valid_prefix_moves':len(trace),
                               'manual_replay2_identity_match':manual_match,'first_stop':error,'trace':trace})
    candidates.sort(key=lambda c:c['valid_prefix_moves'],reverse=True)
    manual=[c for c in candidates if c['manual_replay2_identity_match']]
    # A partial prefix is never reported as whole-replay acceptance.
    # The earlier claim that replay2 #15 is a commander was withdrawn by the b1
    # ruling. Preserve this comparison as history, never as a hard constraint.
    eligible=candidates
    unresolved=any(c['first_stop'] and c['first_stop']['reason']=='unresolved_system_event' for c in eligible)
    complete=any(c['first_stop'] is None for c in eligible)
    return {'sample':sample_path.name,'sha256':parsed['sha256'],'mapping_candidates':64,
            'mode':'deterministic_rule_prefix_diagnostic_not_final_decoder',
            'historical_identity_claim_status':'unconfirmed_after_b1_ruling; not used to filter acceptance',
            'assumptions':{'equal_rank_both_die':equal_rank_both_die,'seat_teams_RTLB':[0,1,0,1],
                           'allow_multiple_arcs':allow_multiple_arcs,'f5':'stop_unresolved','flag_pad':'not_interpreted'},
            'status':'move_stream_valid' if complete else 'needs_system_event_decoding' if unresolved else 'no_mapping_reaches_first_system_event',
            'best_candidates':candidates[:4],'manual_identity_compatible_candidates':manual}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--board',type=Path,default=Path('data/board.json'))
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--equal-rank-outcome',choices=['both','def'],default='both')
    parser.add_argument('--allow-multiple-arcs',action='store_true')
    parser.add_argument('samples',type=Path,nargs='+')
    args=parser.parse_args();results=[audit_sample(args.board,path,args.equal_rank_outcome=='both',args.allow_multiple_arcs) for path in args.samples]
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(results,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    for result in results:
        best=result['best_candidates'][0];manual=result['manual_identity_compatible_candidates']
        print(json.dumps({'sample':result['sample'],'status':result['status'],
                          'longest_prefix':best['valid_prefix_moves'],
                          'manual_compatible_longest_prefix':manual[0]['valid_prefix_moves'] if manual else None,
                          'first_stop':best['first_stop']['reason'] if best['first_stop'] else None}))
    return int(any(r['status']!='move_stream_valid' for r in results))

if __name__=='__main__':raise SystemExit(main())
