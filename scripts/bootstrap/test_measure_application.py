import unittest

from measure_application import check_module_limit, summarize


class ApplicationReport(unittest.TestCase):
    def test_machine_references_are_separate_from_runtime_counts(self):
        report = summarize(["object memory relocations memcpy=2 memmove=0 memset=3",
                            "runtime metrics kind=dynamic totalCopies=21 zeroFills=32"])
        self.assertEqual(report["objectMemoryRelocations"], dict(memcpy=2, memmove=0, memset=3))
        self.assertIsNone(summarize(["object memory relocations unavailable"])["objectMemoryRelocations"])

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

    def test_parallel_codegen_has_separate_timings(self):
        report = summarize(["codegen units=4", "build llvmOpt 12 ns",
                            "build llvmSplit 2 ns", "build llc 6 ns", "build objects 21 ns"])
        self.assertEqual(report["codegenUnits"], 4)
        self.assertEqual(report["buildNs"], dict(llvmOpt=12, llvmSplit=2, llc=6, objects=21))
        self.assertEqual(report["largestFrames"], [])

    def test_skipped_emission_is_not_late_removal(self):
        report = summarize(["LLVM early skippedBodies=72 skippedWrappers=12",
                            "build nativeDemand 21 ns", "LLVM unreachable definitions=2 bytes=16",
                            "build llvmPreOpt 16 ns", "build llvmSplit 2 ns", "build llvmOpt 24 ns"])
        self.assertEqual(report["early"], dict(skippedBodies=72, skippedWrappers=12))
        self.assertEqual(report["unreachable"], dict(definitions=2, irBytes=16))
        self.assertEqual(report["buildNs"], dict(nativeDemand=21, llvmPreOpt=16, llvmSplit=2, llvmOpt=24))
        self.assertIsNone(summarize(["LLVM cache hit"])["early"])

    def test_generated_definitions_and_omitted_ir_are_distinct(self):
        report = summarize(["function App.view @native.1 irBytes=700 emitNs=3",
                            "build reachability 23 ns",
                            "LLVM unreachable definitions=2 bytes=300"])
        self.assertEqual(report["unreachable"], dict(definitions=2, irBytes=300))
        self.assertEqual(report["buildNs"]["reachability"], 23)
        self.assertEqual(report["largestDefinitionsBySource"][0]["irBytes"], 700)
        self.assertIsNone(summarize(["LLVM cache hit"])["unreachable"])

    def test_limits_count_objects_separately_from_ir_modules(self):
        report = summarize(["LLVM cache partial modules=6 reusedModules=5 compiledModules=1 "
                            "irModules=35 loweredIrModules=2 skippedExtractions=5", "build total 42 ns"])
        self.assertEqual(report["cacheCounts"]["loweredIrModules"], 2)
        check_module_limit(report, 1)
        with self.assertRaisesRegex(SystemExit, "Recompiled object count 1 exceeds limit 0"):
            check_module_limit(report, 0)
        hit = summarize(["LLVM cache hit modules=6 reusedModules=6 compiledModules=0", "build total 13 ns"])
        check_module_limit(hit, 0)

    def test_incomplete_or_inconsistent_counts_do_not_pass(self):
        for lines in (
            ["LLVM cache hit", "build total 9 ns"],
            ["LLVM cache hit modules=3 reusedModules=3 compiledModules=0"],
            ["LLVM cache partial modules=4 reusedModules=2 compiledModules=1", "build total 12 ns"],
        ):
            with self.subTest(lines=lines), self.assertRaises(SystemExit):
                check_module_limit(summarize(lines), 1)

    def test_cached_build_has_no_frame_data(self):
        report = summarize(["LLVM cache hit", "build total 13 ns"])
        self.assertEqual(report["cache"], "LLVM cache hit")
        self.assertEqual(report["largestFrames"], [])
        self.assertIsNone(report["helpers"])


if __name__ == "__main__":
    unittest.main()
