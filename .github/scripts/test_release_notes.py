# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Tests for release-notes.py: python3 -m unittest discover -s .github/scripts"""

import importlib.util
import pathlib
import unittest
import unittest.mock

spec = importlib.util.spec_from_file_location(
    "release_notes", pathlib.Path(__file__).with_name("release-notes.py")
)
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)

SUBJECTS = [
    "feat(desktop): mirror toolbar as a side bar or a compact row (#729)",
    "fix(core): count addresses inside this device's own networks as local (#796)",
    "docs: match the guide",
    "fix(desktop): show the PC's pointer on the phone when it controls the PC (#781)",
    "perf(core): files are hashed on several threads",
    "chore: update curve25519-dalek",
    "fix(core): count addresses inside this device's own networks as local (#796)",
]


class CommitNotes(unittest.TestCase):
    def test_summary_then_the_full_list_in_a_section(self):
        out = notes.commits_notes("nightly", SUBJECTS)
        first, rest = out.split("\n", 1)
        self.assertEqual(
            first,
            "This nightly brings 1 new feature, 2 fixes and 1 speed-up. New: mirror toolbar as a side bar"
            " or a compact row (#729). Fixed: count addresses inside this device's own networks as local"
            " (#796); show the PC's pointer on the phone when it controls the PC (#781).",
        )
        self.assertIn("<details>\n<summary>Everything in this nightly (4 changes)</summary>\n\n**New**", rest)
        self.assertIn("**Fixed**\n\n- Count addresses", rest)
        self.assertIn("**Faster**\n\n- Files are hashed on several threads", rest)
        self.assertTrue(rest.rstrip().endswith("</details>"))
        self.assertNotIn("curve25519", out)
        self.assertNotIn("guide", out)

    def test_a_given_summary_replaces_the_written_one(self):
        out = notes.commits_notes("nightly", SUBJECTS, "Toolbar layouts and steadier connections.")
        self.assertTrue(out.startswith("Toolbar layouts and steadier connections.\n\n<details>"))

    def test_nothing_to_list(self):
        self.assertEqual(notes.commits_notes("canary", ["docs: x", "chore: y"]), "")
        self.assertEqual(notes.commits_notes("canary", ["docs: x"], "Just docs."), "Just docs.\n")

    def test_a_squash_merge_keeps_only_the_issue_number(self):
        changes = notes.typed_changes(["fix(desktop): show the pointer (#781) (#795)"])
        self.assertEqual(changes, [("fix", "Show the pointer (#781)")])

    def test_the_iphone_app_is_left_out_until_people_can_get_it(self):
        iphone = [
            "feat(ios): the PC's outputs, each with its own volume (#1731)",
            "fix(iphone): its rows stay out of Settings' search",
            "feat(desktop): an iPhone's texts over Bluetooth",
            "fix(core): a visit has one question",
            "fix(core): only so many doorbell setups at once",
            "fix(core): a share sheet stays on this network while it sends",
        ]
        others = ["feat(desktop): previous versions, and audio of its own", "fix(android): one tap in the share sheet sends once"]
        out = notes.commits_notes("nightly", iphone + others)
        self.assertEqual(out, notes.commits_notes("nightly", others))
        self.assertIn("(2 changes)", out)
        self.assertEqual(notes.commits_notes("canary", iphone), "")
        with unittest.mock.patch.object(notes, "IPHONE_APP_IS_OUT", True):
            self.assertEqual(len(notes.typed_changes(iphone + others)), 8)

    def test_names_keep_their_capital(self):
        self.assertEqual(notes.lower_first("PC screen on the phone"), "PC screen on the phone")
        self.assertEqual(notes.lower_first("Windows volume pop-up"), "Windows volume pop-up")
        self.assertEqual(notes.lower_first("Show the pointer"), "show the pointer")


CHANGELOG = """# Changelog

## 0.1.6 (unreleased)

### New

- **Mirror toolbar layouts.** A side bar or a compact row,
  chosen in the window.
- **Swipe between screens.** Three fingers.

### Fixed

- **Pointer shows again.** On Windows.

## 0.1.5 (2026-11-05)

### New

- **Old thing.**
"""


class ChangelogNotes(unittest.TestCase):
    def test_changed_heading_counts_changes(self):
        body = ["### Changed", "- First"]
        self.assertEqual(notes.changelog_summary("1", body), "NectarLink 1 brings 1 change.")
        self.assertEqual(notes.changelog_summary("1", body + ["- Second"]), "NectarLink 1 brings 2 changes.")

    def test_written_summary_from_the_section(self):
        out = notes.changelog_notes("0.1.6", CHANGELOG)
        first, rest = out.split("\n", 1)
        self.assertEqual(
            first,
            "NectarLink 0.1.6 brings 2 new features and 1 fix. Highlights: mirror toolbar layouts;"
            " swipe between screens.",
        )
        self.assertIn("<summary>Everything in 0.1.6 (3 changes)</summary>", rest)
        # Wrapped lines are joined.
        self.assertIn("- **Mirror toolbar layouts.** A side bar or a compact row, chosen in the window.", rest)
        self.assertNotIn("Old thing", out)

    def test_a_lead_paragraph_is_the_summary(self):
        text = CHANGELOG.replace(
            "## 0.1.6 (unreleased)\n\n", "## 0.1.6 (unreleased)\n\nToolbar layouts, screen swipes\nand fixes.\n\n"
        )
        out = notes.changelog_notes("0.1.6", text)
        self.assertTrue(out.startswith("Toolbar layouts, screen swipes and fixes.\n\n<details>"))

    def test_lead_paragraphs_stay_apart(self):
        text = CHANGELOG.replace(
            "## 0.1.6 (unreleased)\n\n", "## 0.1.6 (unreleased)\n\nToolbar layouts\nand fixes.\n\n**Mac users** need\nmacOS 14.4.\n\n"
        )
        out = notes.changelog_notes("0.1.6", text)
        self.assertTrue(out.startswith("Toolbar layouts and fixes.\n\n**Mac users** need macOS 14.4.\n\n<details>"))

    def test_no_section(self):
        self.assertEqual(notes.changelog_notes("9.9.9", CHANGELOG), "")

    def test_downloads_show_outside_the_section(self):
        text = CHANGELOG.replace(
            "## 0.1.6 (unreleased)\n\n",
            "## 0.1.6 (2026-12-01)\n\nLead.\n\n### Downloads\n\n| Download | For |\n|---|---|\n| [a.exe](x) | Windows |\n\n",
        )
        out = notes.changelog_notes("0.1.6", text)
        self.assertTrue(out.startswith("Lead.\n\n### Downloads\n\n| Download | For |\n|---|---|\n| [a.exe](x) | Windows |\n\n<details>"))
        self.assertIn("<summary>Everything in 0.1.6 (3 changes)</summary>", out)
        self.assertEqual(out.count("### Downloads"), 1)

    def test_notes_too_long_for_github_stop_at_a_whole_item(self):
        items = "".join(f"- **Change {i}.** " + " ".join(["words"] * 60) + "\n" for i in range(600))
        text = f"## 0.1.6 (2026-12-01)\n\nLead.\n\n### New\n\n{items}\n### Fixed\n\n- **Last.**\n"
        out = notes.changelog_notes("0.1.6", text)
        self.assertLessEqual(len(out), notes.MAX_NOTES)
        self.assertIn("<summary>Everything in 0.1.6 (601 changes)</summary>", out)
        kept = out.count("\n- **")
        self.assertGreater(kept, 100)
        self.assertIn(
            f"And {601 - kept} more changes in [CHANGELOG.md](https://github.com/offhive/nectarlink/blob/v0.1.6/CHANGELOG.md).",
            out,
        )
        self.assertTrue(out.rstrip().endswith("</details>"))
        # Every list line is whole.
        for line in out.splitlines():
            if line.startswith("- **Change"):
                self.assertTrue(line.endswith("words"), line[-20:])


class ReleaseCheck(unittest.TestCase):
    READY = """# Changelog

## 0.1.8 (2027-01-02)

What's in it.

### Downloads

| Download | For |
|---|---|
| [Nectarlink-0.1.8-x64-setup.exe](https://github.com/o/r/releases/download/v0.1.8/Nectarlink-0.1.8-x64-setup.exe) | Windows |

All are listed in [SHA256SUMS.txt](https://github.com/o/r/releases/download/v0.1.8/SHA256SUMS.txt).

### New

- **Thing.**

## 0.1.7 (2026-12-14)

### New
"""

    def problems(self, *change):
        return notes.changelog_problems("0.1.8", self.READY.replace(*change) if change else self.READY)

    def test_a_finished_section_passes(self):
        self.assertEqual(self.problems(), [])

    def test_what_is_missing_is_said(self):
        for change, said in [
            (("## 0.1.8 (2027-01-02)", "## 0.1.8 (unreleased)"), "no date"),
            (("What's in it.\n", ""), "no summary"),
            (("### Downloads", "### Files"), "isn't the first part"),
            (("| [Nectarlink", "[Nectarlink"), "no table"),
            (("download/v0.1.8/Nectarlink-0.1.8", "download/v0.1.7/Nectarlink-0.1.7"), "0.1.7's"),
            (("download/v0.1.8/Nectarlink-0.1.8", "download/v0.1.8/Nectarlink-0.1.7"), "name isn't"),
            (("## 0.1.8", "## 0.1.9"), "no \"## 0.1.8\" section"),
        ]:
            with self.subTest(said):
                found = self.problems(*change)
                self.assertEqual(len(found), 1, found)
                self.assertIn(said, found[0])


if __name__ == "__main__":
    unittest.main()
