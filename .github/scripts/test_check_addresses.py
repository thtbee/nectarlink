# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_check_addresses.py"""

import subprocess
import tempfile
import unittest
from pathlib import Path

import check_addresses
from check_addresses import OLD_ON_PURPOSE, grep, problems

CHANGELOG = "# Changelog\n\n## 0.1.10 (unreleased)\n- new\n\n## 0.1.9 (2027-01-20)\n- old\n"
LISTED = [(file, 9, "thtbee/nectarlink") for file in OLD_ON_PURPOSE]


class CheckAddresses(unittest.TestCase):
    def found(self, *lines: tuple[str, int, str]) -> list[str]:
        return problems(LISTED + list(lines), CHANGELOG)

    def test_what_is_listed_may_name_it(self):
        self.assertEqual(self.found(), [])

    def test_a_link_anywhere_else_is_named(self):
        for text in (
            "https://github.com/thtbee/nectarlink/issues/5",
            "see [it](https://GitHub.com/Thtbee/NectarLink)",
            "https://raw.githubusercontent.com/thtbee/nectarlink/main/x.png",
            "nix run github:thtbee/nectarlink/v0.1.9",
            "git@github.com:thtbee/nectarlink.git",
            "url%3A%2F%2Fgithub.com%2Fthtbee%2Fnectarlink%22",
            "gh-releases-zsync|thtbee|nectarlink|latest|",
            "thtbee/nectarlink#148",
        ):
            found = self.found(("docs/guide/a.md", 3, text))
            self.assertEqual(len(found), 1, text)
            self.assertTrue(found[0].startswith("docs/guide/a.md:3: "), found)

    def test_what_only_looks_like_it_is_fine(self):
        for text in (
            "https://github.com/offhive/nectarlink",
            "com.thtbee.nectarlink",
            "https://github.com/thtbee/graphite",
            "https://github.com/thtbee/nectarlink-example",
            "* @thtbee",
            "https://x.com/thtbee_",
            "302257494+thtbee@users.noreply.github.com",
        ):
            self.assertEqual(self.found(("docs/guide/a.md", 3, text)), [], text)

    def test_the_changelog_keeps_its_history_and_gets_no_new_ones(self):
        link = "https://github.com/thtbee/nectarlink/issues/5"
        self.assertEqual(self.found(("CHANGELOG.md", 7, link)), [])
        self.assertEqual(len(self.found(("CHANGELOG.md", 4, link))), 1)

    def test_an_entry_nobody_needs_has_to_go(self):
        found = problems(LISTED[1:], CHANGELOG)
        self.assertEqual(len(found), 1)
        self.assertIn(LISTED[0][0], found[0])

    def test_it_finds_them_in_a_repository(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            subprocess.run(["git", "init", "-q", folder], check=True)
            (root / "a b.md").write_text("one\nhttps://github.com/thtbee/nectarlink: two\n", encoding="utf-8")
            (root / "picture.png").write_bytes(b"\0thtbee/nectarlink\0")
            self.assertEqual(grep(root), [("a b.md", 2, "https://github.com/thtbee/nectarlink: two")])

    def test_this_repository_passes(self):
        changelog = (check_addresses.ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        self.assertEqual(problems(grep(check_addresses.ROOT), changelog), [])


if __name__ == "__main__":
    unittest.main()
