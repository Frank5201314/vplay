import json
from pathlib import Path
import sys
import unittest

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from build_reported_board import build

class ReportedBoardTests(unittest.TestCase):
    def test_rebuild_is_identical_and_every_edge_has_source(self):
        board,evidence=build(ROOT/'materials/jgs-v2')
        self.assertEqual(board,json.loads((ROOT/'data/board.json').read_text()))
        self.assertEqual(json.loads(json.dumps(evidence)),json.loads((ROOT/'data/board.evidence.json').read_text(encoding='utf-8')))
        self.assertEqual(len(board['nodes']),145)
        self.assertEqual(evidence['rail_edges'],104)
        self.assertEqual(sum(e['source']=='reference_only' for e in evidence['edges']),8)
        self.assertTrue(all(e['source'] for e in evidence['edges']))
        self.assertEqual(sum(e['source']=='user_ruling' for e in evidence['edges']),4)
        self.assertEqual(sum(len(n['rails']) for n in board['nodes']),208)
        self.assertEqual(sum(e['arc'] for n in board['nodes'] for e in n['rails']),8)

if __name__=='__main__':unittest.main()
