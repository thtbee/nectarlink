# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import importlib.util
import re
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("share", Path(__file__).with_name("share-screen-tests.py"))
share = importlib.util.module_from_spec(spec)
spec.loader.exec_module(share)

SOURCE = """
@MainActor
class Base: XCTestCase {
    func launch() {}
}

final class Big: Base {
    func testA() {
        launch(); launch(); launch()
    }
    func testB() throws {
        for state in states {
            launch()
        }
    }
    private func pictures(_ name: String) {
        for place in places { launch(place) }
        launch()
    }
    func testC() { pictures("c") }
    func testD() async throws {
        expect("nothing opened")
    }
}
"""


class Shares(unittest.TestCase):
    def test_a_test_counts_by_how_often_it_opens_the_app(self):
        self.assertEqual(share.tests([SOURCE]), {"Big/testA": 3, "Big/testB": share.ROUNDS, "Big/testC": 2, "Big/testD": 1})

    def test_every_test_is_in_exactly_one_share(self):
        found = {f"T/t{i}": i % 7 + 1 for i in range(80)}
        for count in (1, 2, 3, 4, 5):
            split = share.shares(found, count)
            self.assertEqual(sorted(sum(split, [])), sorted(found))
            sizes = [sum(found[n] for n in names) for names in split]
            self.assertLessEqual(max(sizes) - min(sizes), 2)

    def test_the_real_tests_are_all_found(self):
        sources = [p.read_text(encoding="utf-8") for p in share.TESTS.rglob("*.swift")]
        named = sum(len(re.findall(r"^\s+func test\w+\(", s, re.M)) for s in sources)
        self.assertEqual(len(share.tests(sources)), named)


if __name__ == "__main__":
    unittest.main()
