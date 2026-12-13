from pathlib import Path
import subprocess
import sys
import unittest
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from audit_b1_hypothesis import audit_raw_b1,replay_hypothesis

class B1EvidenceTests(unittest.TestCase):
    def test_all_518_records_preserve_bytes_and_have_bit2_clear(self):
        result=audit_raw_b1(ROOT/'materials/jgs-v2')
        self.assertEqual(result['move_records'],518)
        self.assertEqual(result['bit2_set_records'],[])
        self.assertEqual(sum(result['low2_counts'].values()),518)

    def test_replay2_clearing_and_followup_are_driven_by_the_general_field(self):
        result=replay_hypothesis(ROOT/'data/board.json',ROOT/'materials/jgs-v2/replay2.jgs',0,(True,True,False,True))
        self.assertFalse(result['formal_acceptance'])
        self.assertEqual(result['moves_applied'],80)
        self.assertEqual(result['occupancy_errors'],[])
        self.assertEqual(result['geometry_errors'],[])
        steps={r['record']['record_index']:r for r in result['trace']}
        self.assertEqual(steps[35]['record']['b1_raw'],3)
        self.assertIsNone(steps[35]['target_after'])
        self.assertEqual(steps[37]['record']['b1_raw'],0x12)
        self.assertEqual(steps[37]['path'],[(6,5),(5,6),(4,6),(3,6)])
        self.assertEqual(steps[37]['target_before'],steps[37]['target_after'])
        self.assertIsNone(steps[37]['source_after'])
        self.assertIsNotNone(steps[41]['target_after'])
        self.assertEqual(steps[42]['source_before'],steps[37]['target_before'])
        self.assertEqual([c['record']['record_index'] for c in result['rank_conflicts']],[35,68,78])
        self.assertIsNotNone(result['stopped_at_system_event'])

    def test_explicit_experimental_flag_is_required(self):
        result=subprocess.run([sys.executable,str(ROOT/'tools/audit_b1_hypothesis.py'),
                               '--output','unused.json'],capture_output=True)
        self.assertEqual(result.returncode,2)
        self.assertIn(b'--experimental-b1-outcomes',result.stderr)

if __name__=='__main__':unittest.main()
