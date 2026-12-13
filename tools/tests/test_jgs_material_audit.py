import importlib.util
from pathlib import Path
import unittest

ROOT=Path(__file__).resolve().parents[2]
SPEC=importlib.util.spec_from_file_location('jgs_material_audit',ROOT/'tools/audit_jgs_materials.py')
audit=importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(audit)

class RawMaterialTests(unittest.TestCase):
    def test_real_headers_counts_and_raw_event_bytes(self):
        for name,length,moves,events in [('replay1',1220,73,7),('replay2',1260,80,4),('replay3',4140,365,7)]:
            raw=(ROOT/'materials/jgs-v2'/f'{name}.jgs').read_bytes()
            parsed=audit.parse_records(raw)
            self.assertEqual(len(raw),length)
            self.assertEqual(parsed['moves'],moves)
            self.assertEqual(parsed['events'],events)
            self.assertEqual(bytes.fromhex(parsed['trailer_hex']),raw[-8:])
            self.assertEqual(parsed['trailer_hex'],{'replay1':'0000000000000000','replay2':'0101000000000000','replay3':'09000000d088c9cd'}[name])
            for record in parsed['records']:
                self.assertEqual(record['raw_hex'],raw[record['offset']:record['offset']+10].hex())

    def test_corrupt_sizes_truncation_magic_and_types_are_errors(self):
        raw=(ROOT/'materials/jgs-v2/replay1.jgs').read_bytes()
        bad=bytearray(raw);bad[18]^=1
        with self.assertRaisesRegex(ValueError,'size'):audit.parse_records(bad)
        bad=bytearray(raw);bad[0]^=1
        with self.assertRaisesRegex(ValueError,'magic'):audit.parse_records(bad)
        bad=bytearray(raw);bad[412]=0
        with self.assertRaisesRegex(ValueError,'record type'):audit.parse_records(bad)
        for length in range(len(raw)):
            with self.assertRaises(ValueError):audit.parse_records(raw[:length])

    def test_report_candidate_and_evidence_gate_are_separate(self):
        candidate=audit.report_candidate()
        self.assertEqual(len(candidate['nodes']),145)
        self.assertEqual(len(candidate['junctions']),20)
        for field in ['roads','rails']:
            self.assertTrue(all(a!=b for a,b in candidate[field]))
            self.assertEqual(len(candidate[field]),len(set(candidate[field])))
        result=audit.audit_topology(ROOT/'materials/jgs-v2')
        self.assertFalse(result['gate_passed'])
        self.assertGreater(result['unobserved_node_count'],0)
        self.assertGreater(result['roads_without_direct_endpoint_witness'],0)

if __name__=='__main__':unittest.main()
