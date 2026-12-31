import contextlib
import io
from pathlib import Path
import runpy
import unittest

parser = runpy.run_path(str(Path(__file__).with_name("verify-instrumentation.py")))
EXPECTED, PROOF, verify = (parser[k] for k in ("EXPECTED", "PROOF", "verify"))


def status(code, **fields):
    return "".join(f"INSTRUMENTATION_STATUS: {k}={v}\n" for k, v in fields.items()) + f"INSTRUMENTATION_STATUS_CODE: {code}\n"


def receipt(phase, keys=None, n=None, change=None):
    owner, proof = PROOF[phase]
    keys = list(sorted(EXPECTED[phase]) if keys is None else keys)
    n = len(keys) if n is None else n
    parts = []
    for i, (c, m) in enumerate(keys):
        fields = {"class": c, "test": m, "id": "AndroidJUnitRunner", "numtests": n, "current": i + 1}
        parts.append(status(1, **fields))
        if (c, m) == owner:
            parts.append(status(2, literustProof=proof))
        parts.append(status(0, **fields))
    parts.append(f"INSTRUMENTATION_RESULT: stream=\nTime: 1\n\nOK ({n} test{'s' if n != 1 else ''})\n\nINSTRUMENTATION_CODE: -1\n")
    return "".join(parts)


class InstrumentationVerifierTest(unittest.TestCase):
    def test_exact_receipts_pass(self):
        for p in EXPECTED:
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                verify(p, receipt(p))
            self.assertIn(PROOF[p][1], out.getvalue())

    def test_incomplete_and_counterfeit_receipts_fail(self):
        p = "warm"
        good = receipt(p)
        keys = sorted(EXPECTED[p])
        proof = status(2, literustProof=PROOF[p][1])
        shortened = keys[:-1]
        cases = (
            "", receipt(p, shortened), receipt(p, shortened, len(keys)), receipt(p, keys + keys[:1]),
            good.replace(keys[-1][1], "differentMethod"), good.replace(keys[-1][0], "wrong.Class"),
            good.replace("INSTRUMENTATION_STATUS_CODE: 0", "INSTRUMENTATION_STATUS_CODE: -3", 1),
            good.replace("INSTRUMENTATION_STATUS_CODE: 0", "INSTRUMENTATION_STATUS_CODE: -2", 1),
            good.replace("numtests=7", "numtests=6", 1), good.replace("OK (7 tests)", "OK (6 tests)"),
            good.replace(proof, ""), good.replace(proof, proof * 2), proof + good.replace(proof, ""),
            good.replace(PROOF[p][1], PROOF["cold"][1]), good.replace("literustProof=", "stream="),
            good.replace("INSTRUMENTATION_CODE: -1", ""), good + "INSTRUMENTATION_CODE: -1\n",
            good.replace("INSTRUMENTATION_CODE: -1", "INSTRUMENTATION_CODE: 0"),
            good.replace("INSTRUMENTATION_STATUS_CODE: 1", "INSTRUMENTATION_STATUS_CODE: 0", 1),
            good + status(2, literustProof=PROOF[p][1]), good + "INSTRUMENTATION_ABORTED: foo\n",
            receipt("cold"),
        )
        for i, example in enumerate(cases):
            with self.subTest(i=i), self.assertRaises(ValueError):
                verify(p, example)
