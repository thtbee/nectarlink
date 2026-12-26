# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("lost", Path(__file__).with_name("lost-apps.py"))
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)

LOST = "Failed to terminate app.nectarlink:36535: Failed to terminate app.nectarlink:0"


def failed(test, *errors):
    lines = [f"<unknown>:0: error: -[NectarLinkUITests.Screens {test}] : {error}" for error in errors]
    return [*lines, f"Test Case '-[NectarLinkUITests.Screens {test}]' failed (154.083 seconds)."]


PASSED = ["Test Case '-[NectarLinkUITests.Screens testFine]' passed (5.1 seconds)."]


class LostApps(unittest.TestCase):
    def test_the_ones_the_simulator_lost_are_named(self):
        gone = "Application 'app.nectarlink' does not have a process ID"
        late = (
            "Failed to launch <XCUIApplicationImpl: 0x1 app.nectarlink at /x/NectarLink.app> via Xcode: "
            "Timed out while launching application via Xcode."
        )
        self.assertEqual(script.lost(failed("testScan", late)), ["NectarLinkUITests/Screens/testScan"])
        log = PASSED + failed("testDoctor", LOST) + failed("testReport", gone)
        self.assertEqual(script.lost(log), ["NectarLinkUITests/Screens/testDoctor", "NectarLinkUITests/Screens/testReport"])

    def test_nothing_is_tried_again_when_something_else_failed_too(self):
        missing = 'XCTAssertTrue failed - "Ready." isn\'t there'
        self.assertIsNone(script.lost(failed("testDoctor", LOST) + failed("testShare", missing)))
        self.assertIsNone(script.lost(failed("testDoctor", missing, LOST)))

    def test_a_failure_without_its_words_is_no_lost_app(self):
        self.assertIsNone(script.lost(failed("testDoctor")))
        self.assertIsNone(script.lost(PASSED))

    def test_a_test_that_was_cut_off_counts_as_well(self):
        stopped = ["<unknown>:0: error: -[NectarLinkUITests.Screens testLong] : exceeded execution time allowance"]
        self.assertIsNone(script.lost(stopped + failed("testDoctor", LOST)))

    def test_an_ios_that_went_names_every_test_without_an_end(self):
        asked = [f"NectarLinkUITests/Screens/{test}" for test in ("testFine", "testCutOff", "testNever")]
        gone = ["Unable to boot device because we cannot determine the runtime bundle."]
        self.assertEqual(script.lost(PASSED + gone, asked), asked[1:])
        self.assertIsNone(script.lost(PASSED, asked), "without its words, nothing says why")
        other = ["Device: SimDevice : iPhone 17 (6E25) : runtime={ com.apple.CoreSimulator.SimRuntime.iOS-26-5: (null) }, x"]
        self.assertEqual(script.lost(PASSED + other, asked), asked[1:])
        busy = ["NectarLinkUITests-Runner (36546) encountered an error (The test runner failed to initialize for UI testing. (x))"]
        self.assertEqual(script.lost(busy, asked), asked)
        real = failed("testShare", "XCTAssertTrue failed")
        self.assertIsNone(script.lost(PASSED + gone + real, asked))


if __name__ == "__main__":
    unittest.main()
