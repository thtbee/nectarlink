# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_kept_nightlies.py

nightly.yml deletes old nightlies with their tags. One that a workflow fetches or updates from
has to be among those it keeps."""

import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[1] / "workflows"
TAG = r"v\d+\.\d+\.\d+-nightly\.\d+"


class KeptNightlies(unittest.TestCase):
    def test_every_nightly_a_workflow_needs_is_kept(self):
        kept = set(re.findall(rf'"\$tag" = "({TAG})"', (WORKFLOWS / "nightly.yml").read_text(encoding="utf-8")))
        self.assertTrue(kept)
        for workflow in WORKFLOWS.glob("*.yml"):
            text = workflow.read_text(encoding="utf-8")
            needed = set(re.findall(rf"(?:refs/tags/|-From |git archive |from: .*?)({TAG})", text))
            self.assertLessEqual(needed, kept, workflow.name)


if __name__ == "__main__":
    unittest.main()
