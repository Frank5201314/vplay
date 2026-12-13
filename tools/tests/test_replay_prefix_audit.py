from pathlib import Path
import sys
import unittest
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from audit_replay_prefix import audit_prefix
from jgs_board import BoardOracle

class PrefixEvidenceTests(unittest.TestCase):
    def test_first_battle_occupancy_does_not_require_piece_identity(self):
        result=audit_prefix(ROOT/'data/board.json',ROOT/'materials/jgs-v2/replay2.jgs')
        self.assertEqual(result['record']['record_index'],14)
        self.assertEqual(result['record']['offset'],0x228)
        self.assertEqual(len(result['applied']),14)
        occupied={tuple(item['point']):item['owner_canonical'] for item in result['occupied_before_battle']}
        for point in [(3,10),(5,9),(6,10)]:self.assertEqual(occupied[point],result['source_owner_canonical'])
        self.assertNotEqual(occupied[(6,11)],result['source_owner_canonical'])
        oracle=BoardOracle(ROOT/'data/board.json')
        self.assertTrue(oracle.rail_path_ok((4,10),(6,11),occupied,10))
        self.assertEqual(result['status'],'first_battle_path_possible')

if __name__=='__main__':unittest.main()
