from pathlib import Path
import sys
import unittest
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from audit_jgs_reference import record,replay_probe
from solve_jgs4_data import load_data_reference

class StrictReferenceTests(unittest.TestCase):
    def setUp(self):
        self.path=ROOT/'materials/jgs-v2/solve_jgs4.py'
        self.reference,self.tree=load_data_reference(ROOT/'data/board.json',self.path)

    def test_occupied_target_must_pass_geometry_before_battle(self):
        layouts=[bytearray(30) for _ in range(4)]
        layouts[0][0]=5;layouts[1][17]=13
        result=replay_probe(self.reference,self.path,layouts,[record((11,6),(8,2))],self.tree)
        self.assertEqual(result['battles'],0)
        self.assertEqual(len(result['violations']),1)

    def test_legal_capture_is_not_rejected_for_occupied_terminal(self):
        layouts=[bytearray(30) for _ in range(4)]
        layouts[0][0]=13;layouts[1][0]=12
        result=replay_probe(self.reference,self.path,layouts,[record((11,6),(6,5))],self.tree)
        # Ordinary geometry is forbidden here, but an engineer has a rail path.
        self.assertEqual(result['violations'],[])
        self.assertEqual(result['battles'],1)

    def test_bomb_and_enemy_camp_contracts(self):
        self.assertEqual(self.reference.resolve_battle(4,2),'both')
        layouts=[bytearray(30) for _ in range(4)]
        layouts[1][0]=5;layouts[2][6]=13
        result=replay_probe(self.reference,self.path,layouts,[record((6,5),(5,6)),record((5,6),(5,7),1),record((5,7),(4,7),2)],self.tree)
        self.assertTrue(result['violations'])
        self.assertEqual(result['battles'],0)
        self.assertEqual(result['sequence'],['T','T'])

if __name__=='__main__':unittest.main()
