import importlib.util
from pathlib import Path
import unittest

ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location('reference_audit',ROOT/'tools/audit_jgs_reference.py')
audit=importlib.util.module_from_spec(spec);spec.loader.exec_module(audit)

class ReferenceAuditTests(unittest.TestCase):
    def test_counterexamples_are_detected_without_modifying_reference(self):
        import hashlib
        path=ROOT/'materials/jgs-v2/solve_jgs4.py';before=hashlib.sha256(path.read_bytes()).hexdigest()
        result=audit.audit_reference(path.parent)
        self.assertEqual(result['failed'],4)
        self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),before)
        self.assertEqual(result['tests'][1]['probe']['battles'],1)
        self.assertEqual(result['tests'][2]['probe']['battles'],1)

if __name__=='__main__':unittest.main()
