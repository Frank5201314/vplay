from pathlib import Path
import sys
import subprocess
import tempfile
import unittest
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from audit_jgs_strict_prefix import audit_sample

class StrictPrefixTests(unittest.TestCase):
    def test_unknown_system_event_stops_before_any_later_move(self):
        original=(ROOT/'materials/jgs-v2/replay2.jgs').read_bytes()
        data=bytearray(original[:412]+bytes([0xf5])+bytes(9)+original[412:422]+bytes(8))
        data[18:20]=(len(data)-24).to_bytes(2,'little')
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)/'system-first.jgs';path.write_bytes(data)
            result=audit_sample(ROOT/'data/board.json',path)
            command=subprocess.run([sys.executable,str(ROOT/'tools/audit_jgs_strict_prefix.py'),
                                    '--board',str(ROOT/'data/board.json'),'--output',str(Path(folder)/'report.json'),str(path)],capture_output=True)
            self.assertEqual(command.returncode,1)
        self.assertEqual(result['status'],'needs_system_event_decoding')
        self.assertEqual(result['mapping_candidates'],64)
        for candidate in result['best_candidates']:
            self.assertEqual(candidate['valid_prefix_moves'],0)
            self.assertEqual(candidate['first_stop']['reason'],'unresolved_system_event')

if __name__=='__main__':unittest.main()
