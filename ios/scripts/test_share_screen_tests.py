# SPDX-License-Identifier: GPL-3.0-or-later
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
    func testB() { launch() }
}

final class Small: Base {
    func testC() { launch() }
}
"""


class Shares(unittest.TestCase):
    def test_classes_count_by_how_often_they_open_the_app(self):
        self.assertEqual(share.classes([SOURCE]), {"Big": 4, "Small": 1})

    def test_every_class_is_in_exactly_one_share(self):
        found = {f"T{i}": i % 7 + 1 for i in range(20)}
        for count in (1, 2, 3, 5):
            split = share.shares(found, count)
            self.assertEqual(sorted(sum(split, [])), sorted(found))
            sizes = [sum(found[n] for n in names) for names in split]
            self.assertLessEqual(max(sizes) - min(sizes), 7)

    def test_the_real_tests_are_all_found(self):
        sources = [p.read_text(encoding="utf-8") for p in share.TESTS.rglob("*.swift")]
        found = share.classes(sources)
        named = {n for s in sources for n in re.findall(r"class (\w+Tests)\b", s)}
        self.assertEqual(set(found), named)


if __name__ == "__main__":
    unittest.main()
