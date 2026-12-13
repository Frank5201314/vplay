from pathlib import Path
import sys
import unittest
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from jgs_board import BoardOracle

class ArcGeometryTests(unittest.TestCase):
    def setUp(self):
        self.oracle=BoardOracle(ROOT/'data/board.json')

    def test_all_four_arcs_continue_in_both_directions(self):
        for source,target in [((4,6),(6,4)),((10,4),(12,6)),
                              ((4,10),(6,12)),((10,12),(12,10))]:
            for start,end in [(source,target),(target,source)]:
                with self.subTest(start=start,end=end):
                    for code in (10,13):
                        self.assertTrue(self.oracle.rail_path_ok(start,end,{start:True,end:True},code))

    def test_ordinary_right_angle_is_not_an_arc(self):
        self.assertFalse(self.oracle.rail_path_ok((6,4),(8,6),{},10))
        self.assertTrue(self.oracle.rail_path_ok((6,4),(8,6),{},13))

    def test_capture_terminal_does_not_remove_intermediate_blockers(self):
        occupied={(4,10):True,(6,11):True,(6,10):True,(5,9):True,(3,10):True}
        self.assertTrue(self.oracle.rail_path_ok((4,10),(6,11),occupied,10))
        occupied[(5,10)]=True
        for code in (10,13):self.assertFalse(self.oracle.rail_path_ok((4,10),(6,11),occupied,code))

if __name__=='__main__':unittest.main()
