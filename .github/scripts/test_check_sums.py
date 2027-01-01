# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_check_sums.py

Runs the script with a stand-in for `gh`, which only knows a proof under the names in PROOFS."""

import base64
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
COPIES = HERE.parent / "attestations"
OLD, NEW = "thtbee/nectarlink", "offhive/nectarlink"
GH = """#!/bin/sh
echo "$*" >> "$THERE/asked"
case " $PROOFS " in *" $5 "*) exit 0 ;; esac
case "$*" in *--bundle*) exit "${COPY:-0}" ;; esac
exit 1
"""


@unittest.skipIf(os.name == "nt", "needs the runner's bash")
class CheckSums(unittest.TestCase):
    def ask(self, tag: str, repository: str, proofs: str = "", copy: int = 0) -> tuple[bool, list[str]]:
        with tempfile.TemporaryDirectory() as folder:
            gh = Path(folder) / "gh"
            gh.write_text(GH, encoding="utf-8")
            gh.chmod(0o755)
            env = {"PATH": f"{folder}:{os.environ['PATH']}", "THERE": folder, "GITHUB_REPOSITORY": repository}
            done = subprocess.run(
                ["bash", str(HERE / "check-sums.sh"), tag, "SHA256SUMS.txt"],
                capture_output=True,
                text=True,
                env=os.environ | env | {"PROOFS": proofs, "COPY": str(copy)},
            )
            return done.returncode == 0, (Path(folder) / "asked").read_text(encoding="utf-8").splitlines()

    def test_the_name_of_now_is_asked_first_and_is_enough(self):
        for tag, repository in (("v0.1.8", OLD), ("v0.1.9", OLD), ("v0.1.9", NEW)):
            ok, asked = self.ask(tag, repository, proofs=repository)
            self.assertTrue(ok, (tag, repository))
            self.assertEqual(
                asked,
                [
                    f"attestation verify SHA256SUMS.txt --repo {repository} --signer-workflow "
                    f"{repository}/.github/workflows/release.yml --source-ref refs/tags/{tag}"
                ],
            )

    def test_a_release_from_before_the_move_is_checked_by_its_copy(self):
        for tag in ("v0.1.7", "v0.1.8"):
            ok, asked = self.ask(tag, NEW)
            self.assertTrue(ok, tag)
            self.assertEqual(len(asked), 2)
            self.assertIn(
                f"--repo {OLD} --signer-workflow {OLD}/.github/workflows/release.yml --source-ref refs/tags/{tag} --bundle ",
                asked[1],
            )
            self.assertTrue(asked[1].endswith(f"/attestations/{tag}.jsonl"), asked[1])

    def test_a_copy_that_does_not_hold_stops_it(self):
        self.assertFalse(self.ask("v0.1.8", NEW, copy=1)[0])

    def test_the_old_name_counts_for_no_later_release(self):
        for tag in ("v0.1.6", "v0.1.9", "v0.1.80", "v0.2.0"):
            ok, asked = self.ask(tag, NEW, proofs=OLD)
            self.assertFalse(ok, tag)
            self.assertEqual(len(asked), 1, asked)


class Copies(unittest.TestCase):
    def test_each_is_for_the_sums_of_its_tag(self):
        self.assertEqual(sorted(path.stem for path in COPIES.glob("*.jsonl")), ["v0.1.7", "v0.1.8"])
        for path in COPIES.glob("*.jsonl"):
            (line,) = path.read_text(encoding="utf-8").splitlines()
            statement = json.loads(base64.b64decode(json.loads(line)["dsseEnvelope"]["payload"]))
            self.assertEqual([s["name"] for s in statement["subject"]], ["SHA256SUMS.txt"])
            workflow = statement["predicate"]["buildDefinition"]["externalParameters"]["workflow"]
            self.assertEqual(workflow["ref"], f"refs/tags/{path.stem}")
            self.assertEqual(workflow["repository"], f"https://github.com/{OLD}")
            self.assertEqual(workflow["path"], ".github/workflows/release.yml")


if __name__ == "__main__":
    unittest.main()
