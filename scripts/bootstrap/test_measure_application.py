import unittest

from measure_application import summarize


class ApplicationReport(unittest.TestCase):
    def test_source_grouping(self):
        report = summarize([
            "build functions 65 ns",
            "function Logic.press @native.7 irBytes=400 emitNs=32",
            "function Logic.press @native.11 irBytes=100 emitNs=4",
            "function native.7 @gen.7 irBytes=300 emitNs=28",
            "function <helper> @gen.8 irBytes=6 emitNs=1",
            "remark: x.eidos:1:2: 120 stack bytes in function 'value.gen.7'",
            "remark: <unknown>:0:0: 0 stack bytes in function 'gen.8'",
            "build total 105 ns",
        ])
        self.assertEqual(report["buildNs"]["total"], 105)
        self.assertEqual(report["largestFrames"][0],
                         dict(name="Logic.press", symbol="value.gen.7", stackBytes=120))
        self.assertEqual(report["mostDefinitionsBySource"], [
            dict(name="Logic.press", definitions=3, irBytes=800, emitNs=64)])
        self.assertEqual(report["helpers"]["irBytes"], 6)

    def test_cached_build_has_no_frame_data(self):
        report = summarize(["LLVM cache hit", "build total 13 ns"])
        self.assertEqual(report["cache"], "LLVM cache hit")
        self.assertEqual(report["largestFrames"], [])
        self.assertIsNone(report["helpers"])


if __name__ == "__main__":
    unittest.main()
