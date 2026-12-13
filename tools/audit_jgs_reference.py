#!/usr/bin/env python3
"""Reproducible contract counterexamples for the immutable supplied reference.

Synthetic probes are not replay evidence. They test whether the reference can
be used unchanged as a legality oracle under the repository's RULES.md.
"""
import argparse
import ast
import importlib.util
import json
from pathlib import Path

def load_reference(path):
    spec=importlib.util.spec_from_file_location('supplied_solve_jgs4',path)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

def replay_probe(reference,path,layouts,records,tree=None):
    tree=ast.parse(path.read_text(encoding='utf-8')) if tree is None else tree
    analyze=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=='analyze')
    replay=next(n for n in analyze.body if isinstance(n,ast.FunctionDef) and n.name=='replay')
    namespace=dict(vars(reference));namespace.update(LAYOUTS=layouts,recs=records,
        HQ={'T':{(7,0),(9,0)},'B':{(7,16),(9,16)},'L':{(0,7),(0,9)},'R':{(16,7),(16,9)}})
    exec(compile(ast.Module(body=[replay],type_ignores=[]),str(path),'exec'),namespace)
    violations,battles,sequence=namespace['replay'](dict(zip('RTLB',range(4))),dict.fromkeys('RTLB',False))
    return {'violations':violations,'battles':len(battles),'sequence':sequence}

def record(source,target,index=0):
    return (0x5f,bytes((0,*source,*target)),bytes(4),412+index*10)

def audit_reference(materials):
    path=materials/'solve_jgs4.py';reference=load_reference(path)
    layouts=[bytearray(30) for _ in range(4)]
    layouts[0][0]=5;layouts[1][17]=13
    teleport=replay_probe(reference,path,layouts,[record((11,6),(8,2))])
    layouts=[bytearray(30) for _ in range(4)]
    layouts[1][0]=5;layouts[2][6]=13
    camp=replay_probe(reference,path,layouts,[record((6,5),(5,6)),record((5,6),(5,7),1),record((5,7),(4,7),2)])
    tests=[
        {'contract':'bomb versus flag: RULES.md §4 bomb priority','expected':'both','actual':reference.resolve_battle(4,2)},
        {'contract':'occupied enemy target still requires legal travel','expected':False,'actual':not teleport['violations'],'probe':teleport},
        {'contract':'enemy camp is protected in every region','expected':False,'actual':not camp['violations'],'probe':camp},
        {'contract':'engineer may capture at occupied terminal after empty intermediate nodes','expected':True,
         'actual':reference.rail_path_ok((6,3),(6,5),{(6,3):('T',13),(6,5):('R',12)},13)},
    ]
    for test in tests:test['passed']=test['actual']==test['expected']
    return {'source':'supplied immutable solve_jgs4.py','probe_kind':'synthetic_rule_contracts_not_real_moves',
            'passed':sum(t['passed'] for t in tests),'failed':sum(not t['passed'] for t in tests),'tests':tests}

def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--materials',type=Path,default=Path('materials/jgs-v2'))
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args(argv);result=audit_reference(args.materials)
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(result,ensure_ascii=False));return int(result['failed']>0)

if __name__=='__main__':raise SystemExit(main())
