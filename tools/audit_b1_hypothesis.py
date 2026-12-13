#!/usr/bin/env python3
"""Evidence-only b1 outcome hypothesis; never emits v1 replay events.

Requires --experimental-b1-outcomes. Initial piece codes and the selected mapping
remain untrusted. Raw b1/high bits are preserved, geometry/rank conflicts are
reported separately, and the first opaque f5 stops the experiment.
"""
import argparse
import collections
import json
from pathlib import Path
from audit_jgs_materials import parse_records
from jgs_board import BoardOracle
from solve_jgs4_data import resolve_battle

OUTCOMES={0:'move',1:'att',2:'def',3:'both'}

def audit_raw_b1(materials):
    samples=[];counts=collections.Counter();bit2=[]
    for name in ['replay1.jgs','replay2.jgs','replay3.jgs']:
        parsed=parse_records((materials/name).read_bytes());moves=[r for r in parsed['records'] if r['type']=='5f']
        local=collections.Counter(r['b1_raw']&3 for r in moves);counts.update(local)
        bit2.extend({'sample':name,'record':r} for r in moves if r['b1_raw']&4)
        samples.append({'sample':name,'sha256':parsed['sha256'],'moves':len(moves),
                        'low2_counts':dict(sorted(local.items())),
                        'records':[{'record_index':r['record_index'],'offset':r['offset'],
                                    'raw_hex':r['raw_hex'],'b1_raw':r['b1_raw'],
                                    'low2':r['b1_raw']&3,'high_bits_raw':r['b1_raw']&0xfc} for r in moves]})
    return {'status':'unconfirmed_field_hypothesis','move_records':sum(counts.values()),
            'low2_counts':dict(sorted(counts.items())),'bit2_set_records':bit2,'samples':samples}

def replay_hypothesis(board_path,sample_path,rotation,mirrors,allow_multiple_arcs=False,equal_rank_both_die=True):
    oracle=BoardOracle(board_path,allow_multiple_arcs);raw=sample_path.read_bytes();parsed=parse_records(raw)
    layouts=[raw[60+88*s:90+88*s] for s in range(4)];position={}
    for node in oracle.nodes.values():
        if node['seat'] is None:continue
        zone=node['seat'];row,col=divmod(node['layout_slot'],5);seat=(zone+rotation)%4
        slot=row*5+(4-col if mirrors[zone] else col);code=layouts[seat][slot]
        if code:position[(node['x'],node['y'])]={'token':seat*30+slot,'zone':zone,'raw_piece_code':code}
    trace=[];occupancy_errors=[];geometry_errors=[];rank_conflicts=[];kind_warnings=[];system=None
    for record in parsed['records']:
        if record['type']!='5f':system=record;break
        source=tuple(record['from_xy']);target=tuple(record['to_xy'])
        attacker=position.get(source);defender=position.get(target);outcome=OUTCOMES[record['b1_raw']&3]
        error=None
        if attacker is None:error='missing_source'
        elif (outcome=='move') != (defender is None):error='outcome_target_occupancy_mismatch'
        elif defender and attacker['zone']%2==defender['zone']%2:error='allied_target'
        if error:
            occupancy_errors.append({'record':record,'reason':error});break
        code=attacker['raw_piece_code'];path=oracle.rail_path(source,target,position,code)
        if path is None and target in oracle.road_neighbors(*source):path=[source,target]
        if path is None or defender and oracle.is_camp_node(*target):
            geometry_errors.append({'record':record,'path':path,'note':'mover class comes from untrusted initial piece code'})
        if code in (2,3) or oracle.nodes[oracle.ids[source]]['kind']=='headquarters':
            kind_warnings.append({'record':record,'raw_piece_code':code})
        if defender:
            predicted=resolve_battle(code,defender['raw_piece_code'],equal_rank_both_die)
            if predicted!=outcome:
                rank_conflicts.append({'record':record,'attacker_raw_code':code,
                                       'defender_raw_code':defender['raw_piece_code'],
                                       'hypothesized_outcome':outcome,'raw_layout_rule_outcome':predicted})
        step={'record':record,'outcome_hypothesis':outcome,'path':path,
              'source_before':attacker['token'],'target_before':defender['token'] if defender else None,
              'attacker_raw_code':code,'defender_raw_code':defender['raw_piece_code'] if defender else None}
        del position[source]
        if outcome in ('move','att'):position[target]=attacker
        elif outcome=='both':del position[target]
        step.update(source_after=None,target_after=position[target]['token'] if target in position else None)
        trace.append(step)
    return {'status':'unconfirmed_b1_hypothesis_only','formal_acceptance':False,
            'sample':sample_path.name,'sha256':parsed['sha256'],'mapping_confirmed':False,
            'rotation':rotation,'mirrors_RTLB':list(mirrors),
            'assumptions':{'low2_outcomes':OUTCOMES,'equal_rank_both_die':equal_rank_both_die,
                           'allow_multiple_arcs':allow_multiple_arcs,'initial_piece_codes':'untrusted',
                           'f5':'stop_opaque','commander_reveals_flag':'not_inferred'},
            'moves_in_file':parsed['moves'],'moves_applied':len(trace),'stopped_at_system_event':system,
            'occupancy_errors':occupancy_errors,'geometry_errors':geometry_errors,
            'rank_conflicts':rank_conflicts,'raw_kind_warnings':kind_warnings,'trace':trace}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--experimental-b1-outcomes',action='store_true')
    parser.add_argument('--materials',type=Path,default=Path('materials/jgs-v2'))
    parser.add_argument('--board',type=Path,default=Path('data/board.json'))
    parser.add_argument('--sample',type=Path,default=Path('materials/jgs-v2/replay2.jgs'))
    parser.add_argument('--rotation',type=int,choices=range(4),default=0)
    parser.add_argument('--mirrors',default='1101',help='RTLB bits; explicit working hypothesis, not a solved mapping')
    parser.add_argument('--allow-multiple-arcs',action='store_true')
    parser.add_argument('--equal-rank-outcome',choices=['both','def'],default='both')
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    if not args.experimental_b1_outcomes:parser.error('--experimental-b1-outcomes is required; this is not a formal decoder')
    if len(args.mirrors)!=4 or any(c not in '01' for c in args.mirrors):parser.error('--mirrors requires four RTLB bits')
    result={'raw_b1':audit_raw_b1(args.materials),
            'experiment':replay_hypothesis(args.board,args.sample,args.rotation,tuple(c=='1' for c in args.mirrors),
                                           args.allow_multiple_arcs,args.equal_rank_outcome=='both')}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    exp=result['experiment']
    print(json.dumps({'formal_acceptance':False,'raw_move_records':result['raw_b1']['move_records'],
                      'bit2_set':len(result['raw_b1']['bit2_set_records']),'moves_applied':exp['moves_applied'],
                      'occupancy_errors':len(exp['occupancy_errors']),'geometry_errors':len(exp['geometry_errors']),
                      'rank_conflict_records':[r['record']['record_index'] for r in exp['rank_conflicts']]}))
    return int(bool(exp['occupancy_errors']))

if __name__=='__main__':raise SystemExit(main())
