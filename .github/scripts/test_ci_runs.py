# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import unittest
from unittest.mock import patch

from ci_runs import last


def run(number, sha, event="push", branch="main"):
    return {"id": number, "head_sha": sha, "event": event, "head_branch": branch}


def fake_api(runs, built):
    """Answers like GitHub's API for `runs`; the runs in `built` built the apps."""

    def api(path):
        if path.startswith("workflows/"):
            event = path.split("event=")[1].split("&")[0]
            return {"workflow_runs": [r for r in runs if r["event"] == event]}
        number = int(path.split("/")[1])
        result = "success" if number in built else "skipped"
        return {"jobs": [{"name": "Windows app (x64)", "conclusion": result}]}

    return api


class LastRun(unittest.TestCase):
    def test_a_docs_push_passes_but_builds_nothing(self):
        api = fake_api([run(3, "docs"), run(2, "code"), run(1, "older")], built={1, 2})
        with patch("ci_runs.api", api):
            self.assertEqual(last("passed"), "docs")
            self.assertEqual(last("built"), "code")

    def test_a_manual_run_counts_like_a_push(self):
        api = fake_api([run(1, "older"), run(2, "by-hand", "workflow_dispatch")], built={1, 2})
        with patch("ci_runs.api", api):
            self.assertEqual(last("built"), "by-hand")

    def test_other_branches_and_no_runs_give_nothing(self):
        for runs in ([], [run(1, "other", branch="topic")]):
            with patch("ci_runs.api", fake_api(runs, built={1})):
                self.assertEqual(last("passed"), "")


if __name__ == "__main__":
    unittest.main()
