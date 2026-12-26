# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Tests for whats_new_zh.py: python3 -m unittest discover -s .github/scripts"""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from whats_new_zh import ROOT, compare, problem, sentence, translations, updated  # noqa: E402

ENGLISH = """# Changelog

Intro.

## 0.1.8 (unreleased)

### New

- **Hide the tray icon.** Turn it on
  in **Settings**.
- **Rotate photos.** Left or right.

### Fixed

- Voice typing works in `Notepad` ([#52](https://x.y/52)).

## 0.1.7 (2026-12-14)

### Downloads

- Not a change.

### New

- **Gamepad.** Play.
- **Shelf.** Keep things.
"""

CHINESE = """# Title

- Anything goes up here.

## 0.1.8

### New

- Hide the tray icon
  隐藏托盘图标
- Rotate photos

## 0.1.7

- Gamepad
  手柄
"""


class WhatsNewZh(unittest.TestCase):
    def test_lines_read_as_the_apps_read_them(self):
        cases = json.loads(
            (ROOT / "core/nectarlink-core/tests/whats-new-lines.json").read_text(encoding="utf-8")
        )
        for entry, line in cases:
            self.assertEqual(sentence(entry), line, entry)

    def test_missing_lines_are_the_newest_versions_only(self):
        missing, unused, errors = compare(ENGLISH, CHINESE)
        self.assertEqual(missing, ["Rotate photos", "Voice typing works in Notepad"])
        self.assertEqual((unused, errors), ([], []))

    def test_a_changed_english_line_is_missing_and_its_chinese_unused(self):
        changed = ENGLISH.replace("Hide the tray icon", "Hide the icon in the tray")
        missing, unused, errors = compare(changed, CHINESE)
        self.assertEqual(missing[0], "Hide the icon in the tray")
        self.assertEqual((unused, errors), (["Hide the tray icon"], []))
        text = updated(changed, CHINESE)
        self.assertIn("- Hide the icon in the tray\n- Rotate photos\n", text)
        self.assertTrue(text.endswith("\n## Unused\n\n- Hide the tray icon\n  隐藏托盘图标\n"))
        # Moved to its new line, it's used again.
        self.assertEqual(updated(changed, text), text)

    def test_an_update_lists_the_newest_version_and_keeps_all_the_chinese(self):
        text = updated(ENGLISH, CHINESE)
        self.assertIn(
            "## 0.1.8\n\n### New\n\n- Hide the tray icon\n  隐藏托盘图标\n- Rotate photos\n\n"
            "### Fixed\n\n- Voice typing works in Notepad\n\n## 0.1.7\n\n### New\n\n- Gamepad\n  手柄\n",
            text,
        )
        self.assertNotIn("Shelf", text)
        self.assertEqual(translations(text)[1], translations(CHINESE)[1])
        self.assertEqual(updated(ENGLISH, text), text)

    def test_a_renamed_or_dated_version_keeps_its_chinese(self):
        renamed = ENGLISH.replace("0.1.8 (unreleased)", "0.2.0 (2027-01-10)")
        self.assertEqual(compare(renamed, CHINESE), compare(ENGLISH, CHINESE))

    def test_markup_links_and_long_lines_are_problems(self):
        for bad in ("隐藏**图标**", "按 `Ctrl+L` 旋转", "见[照片](https://x.y)", "见 https://x.y", "<b>图标</b>", "Tray icon", "图" * 49):
            self.assertIsNotNone(problem(bad), bad)
        for good in ("在 Timeline 中按 Ctrl+L 旋转 90°", "“设置 › 外观”中的新选项", "图" * 48):
            self.assertIsNone(problem(good), good)

    def test_broken_lines_are_errors_with_their_number(self):
        for bad in ("- Rotate photos\n  旋转\n  照片", "- Rotate photos\n旋转照片", "- Rotate photos\n\n  旋转照片", "- Hide the tray icon\n  隐藏图标"):
            errors = translations(CHINESE.replace("- Rotate photos", bad))[2]
            self.assertEqual(len(errors), 1, bad)
            self.assertIn(CHINESE.replace("- Rotate photos", bad).splitlines()[errors[0][0] - 1], bad)


if __name__ == "__main__":
    unittest.main()
