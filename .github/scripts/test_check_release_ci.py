# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import unittest
from unittest.mock import patch

from check_release_ci import BUILDS, check

GREEN = dict(id=42, event="push", head_branch="main", head_sha="tagged", conclusion="success")


def fake_api(runs, passed=BUILDS):
    """Answers like GitHub's API: `runs`, whose jobs in `passed` succeeded."""

    def api(path):
        if path.startswith("workflows/"):
            event = path.split("event=")[1].split("&")[0]
            return {"workflow_runs": [r for r in runs if r["event"] == event]}
        return {"jobs": [{"name": n, "conclusion": "success" if n in passed else "skipped"} for n in BUILDS]}

    return api


class ReleaseGateTests(unittest.TestCase):
    def accepts(self, *runs, **jobs):
        with patch("ci_runs.api", fake_api(runs, **jobs)):
            check("tagged")

    def refuses(self, *runs, **jobs):
        with self.assertRaises(SystemExit) as stopped:
            self.accepts(*runs, **jobs)
        return str(stopped.exception)

    def test_requires_a_green_run_on_the_exact_commit(self):
        self.accepts(GREEN)
        self.refuses()
        for change in ({"head_sha": "ancestor"}, {"head_branch": "other"}, {"event": "pull_request"},
                       {"conclusion": None}, {"conclusion": "failure"}):
            with self.subTest(change=change):
                self.refuses(GREEN | change)

    def test_a_manual_run_stands_in_for_a_push_that_never_ran(self):
        by_hand = GREEN | {"id": 43, "event": "workflow_dispatch"}
        self.accepts(by_hand)
        self.accepts(GREEN | {"conclusion": "cancelled"}, by_hand)
        self.refuses(GREEN | {"conclusion": "cancelled"})

    def test_the_newest_result_counts(self):
        self.accepts(GREEN | {"conclusion": "failure"}, GREEN | {"id": 43, "event": "workflow_dispatch"})
        self.refuses(GREEN, GREEN | {"id": 43, "event": "workflow_dispatch", "conclusion": "failure"})

    def test_a_green_run_needs_real_builds(self):
        for job in ("Android app", "QML tests"):
            self.assertIn(job, self.refuses(GREEN, passed=BUILDS - {job}))


if __name__ == "__main__":
    unittest.main()
