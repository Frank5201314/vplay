#!/usr/bin/env python3
"""Derived greedy audit with data-driven geometry and mandatory capture checks.

The supplied source stays byte-identical. The default derived version fixes
capture geometry, camp protection and bomb priority. --legacy-compat preserves
the old algorithm solely for baseline comparisons. Neither mode decodes f5 or
proves a complete, unique replay interpretation.
"""
import argparse
import ast
from pathlib import Path
import sys
from functools import partial
from types import SimpleNamespace
from jgs_board import BoardOracle

def resolve_battle(attacker,defender,equal_rank_both_die=True):
    if 4 in (attacker,defender):return 'both'
    if attacker==defender:return 'both' if equal_rank_both_die else 'def'
    if defender==2:return 'att'
    if defender==3:return 'att' if attacker==13 else 'def'
    if attacker in (2,3):return 'def'
    return 'att' if attacker<defender else 'def'

def load_data_reference(board_path,reference_path,legacy_compat=False,equal_rank_both_die=True,allow_multiple_arcs=False):
    oracle=BoardOracle(board_path,allow_multiple_arcs)
    tree=ast.parse(reference_path.read_text(encoding='utf-8'))
    analyze=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=='analyze')
    replay=next(n for n in analyze.body if isinstance(n,ast.FunctionDef) and n.name=='replay')
    if not legacy_compat:
        loop=next(n for n in replay.body if isinstance(n,ast.For) and isinstance(n.target,ast.Tuple))
        append_index=next(i for i,n in enumerate(loop.body) if isinstance(n,ast.Expr) and ast.unparse(n)=='seq.append(z)')
        guard=ast.parse('''legal = (tx, ty) in road_neighbors(fx, fy) or rail_path_ok((fx, fy), (tx, ty), board, code)
if not legal:
    viol.append(f"#{k} ({fx},{fy})->({tx},{ty}) 非法走法[{z}{NAMES[code]}]")
    continue
''').body
        camp=next(n for n in loop.body if isinstance(n,ast.If) and 'lc in CAMP_LOCAL' in ast.unparse(n.test))
        camp.test=ast.parse('dst is not None and is_camp_node(tx, ty)',mode='eval').body
        move=next(n for n in loop.body if isinstance(n,ast.If) and ast.unparse(n.test)=='dst is None')
        # The shared guard runs before either the empty-target or battle branch.
        move.body=[move.body[-1]]
        loop.body[append_index:append_index]=guard
    namespace={'__name__':'derived_offline_reference'}
    exec(compile(ast.fix_missing_locations(tree),str(reference_path),'exec'),namespace)
    namespace.update(is_node=oracle.is_node,is_camp_node=oracle.is_camp_node,
                     road_neighbors=oracle.road_neighbors,rail_path_ok=oracle.rail_path_ok)
    if not legacy_compat:namespace['resolve_battle']=partial(resolve_battle,equal_rank_both_die=equal_rank_both_die)
    return SimpleNamespace(**namespace),tree

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--board',type=Path,default=Path('data/board.json'))
    parser.add_argument('--reference',type=Path,default=Path('materials/jgs-v2/solve_jgs4.py'))
    parser.add_argument('--legacy-compat',action='store_true')
    parser.add_argument('--equal-rank-outcome',choices=['both','def'],default='both',help='explicit provisional tie policy, matching RulesConfig')
    parser.add_argument('--allow-multiple-arcs',action='store_true')
    parser.add_argument('files',type=Path,nargs='+')
    args=parser.parse_args();reference,_=load_data_reference(args.board,args.reference,args.legacy_compat,args.equal_rank_outcome=='both',args.allow_multiple_arcs)
    print('Legacy compatibility only: original capture/camp/battle defects retained.' if args.legacy_compat else
          'Strict derived greedy audit: capture paths checked; f5/clearing and final mirror semantics unresolved.',file=sys.stderr)
    print(f'Provisional tie={args.equal_rank_outcome}; allow_multiple_arcs={args.allow_multiple_arcs}',file=sys.stderr)
    for path in args.files:reference.analyze(str(path))

if __name__=='__main__':main()
