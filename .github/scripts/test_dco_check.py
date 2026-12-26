# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import os
import subprocess
import tempfile
import unittest

from dco_check import commits_from_git, from_git_log, problem

ME = "me@example.com"


def commit(message, author=ME, committer=ME, parents=1, login="me", kind="User"):
    return {
        "sha": "0123456789",
        "parents": [{}] * parents,
        "author": {"login": login, "type": kind},
        "commit": {
            "message": message,
            "author": {"email": author},
            "committer": {"email": committer},
        },
    }


class Problem(unittest.TestCase):
    def test_signed_by_the_author_passes(self):
        self.assertIsNone(problem(commit(f"fix: a\n\nSigned-off-by: Me <{ME}>")))

    def test_email_case_doesnt_matter(self):
        self.assertIsNone(problem(commit("fix: a\n\nSigned-off-by: Me <ME@Example.com>")))

    def test_signed_by_the_committer_passes(self):
        message = "fix: a\n\nSigned-off-by: Them <them@example.com>"
        self.assertIsNone(problem(commit(message, author=ME, committer="them@example.com")))

    def test_one_of_several_sign_offs_is_enough(self):
        message = f"fix: a\n\nSigned-off-by: Them <them@example.com>\nSigned-off-by: Me <{ME}>"
        self.assertIsNone(problem(commit(message)))

    def test_no_sign_off_fails(self):
        self.assertIn("no Signed-off-by", problem(commit("fix: a")))

    def test_someone_elses_sign_off_fails(self):
        self.assertIn("not its author", problem(commit("fix: a\n\nSigned-off-by: Them <them@example.com>")))

    def test_a_line_only_mentioning_it_fails(self):
        self.assertIn("no Signed-off-by", problem(commit(f"fix: a\n\nAdd Signed-off-by: Me <{ME}> later")))

    def test_a_sign_off_without_an_email_fails(self):
        self.assertIn("no Signed-off-by", problem(commit("fix: a\n\nSigned-off-by: Me")))

    def test_merge_commits_are_skipped(self):
        self.assertIsNone(problem(commit("Merge branch main", parents=2)))

    def test_bots_are_skipped(self):
        self.assertIsNone(problem(commit("chore: bump", login="dependabot[bot]", kind="Bot")))

    def test_an_unlinked_author_is_still_checked(self):
        item = commit("fix: a")
        item["author"] = None
        self.assertIn("no Signed-off-by", problem(item))


class FromGit(unittest.TestCase):
    """The commits read with git, in a throwaway repository."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.repo = self.dir.name
        self.env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            self.env.pop(name, None)
        self.git("init", "-q", "-b", "main")
        self.base = self.commit("chore: base", signed=True)

    def tearDown(self):
        self.dir.cleanup()

    def git(self, *args, email=ME, name="Me"):
        env = dict(
            self.env,
            GIT_AUTHOR_NAME=name,
            GIT_AUTHOR_EMAIL=email,
            GIT_COMMITTER_NAME=name,
            GIT_COMMITTER_EMAIL=email,
        )
        result = subprocess.run(["git", *args], cwd=self.repo, env=env, capture_output=True, check=True)
        return result.stdout.decode().strip()

    def commit(self, subject, signed, email=ME, name="Me"):
        message = subject + (f"\n\nBody line.\n\nSigned-off-by: {name} <{email}>" if signed else "")
        self.git("commit", "-q", "--allow-empty", "-m", message, email=email, name=name)
        return self.git("rev-parse", "HEAD")

    def checked(self, head, *bases):
        items = commits_from_git(head, bases, self.repo)
        return {item["commit"]["message"].splitlines()[0]: problem(item) for item in items}

    def test_reads_every_commit_past_the_base_oldest_first(self):
        # More than the 250 the pull request commits API returns, made in one git process.
        stream = []
        for n in range(300):
            message = f"fix: {n}\n\nSigned-off-by: Me <{ME}>\n".encode()
            stream.append(f"commit refs/heads/main\nmark :{n + 1}\ncommitter Me <{ME}> 1700000000 +0000\n".encode())
            stream.append(f"data {len(message)}\n".encode() + message)
            stream.append(f"from {self.base}\n".encode() if n == 0 else b"")
        subprocess.run(["git", "fast-import", "--quiet"], cwd=self.repo, env=self.env, input=b"".join(stream), check=True)
        self.git("reset", "-q", "--hard", "main")
        head = self.git("rev-parse", "main")
        items = commits_from_git(head, [self.base], self.repo)
        self.assertEqual(len(items), 300)
        self.assertEqual(items[-1]["sha"], head)
        self.assertEqual([item["commit"]["message"].splitlines()[0] for item in items], [f"fix: {n}" for n in range(300)])
        self.assertTrue(all(problem(item) is None for item in items))

    def test_unsigned_and_wrongly_signed_commits_fail(self):
        self.commit("fix: signed", signed=True)
        self.commit("fix: unsigned", signed=False)
        self.git("commit", "-q", "--allow-empty", "-m", "fix: theirs\n\nSigned-off-by: Them <them@example.com>")
        found = self.checked("HEAD", self.base)
        self.assertIsNone(found["fix: signed"])
        self.assertIn("no Signed-off-by", found["fix: unsigned"])
        self.assertIn("not its author", found["fix: theirs"])
        self.assertNotIn("chore: base", found)

    def test_merges_are_exempt_and_main_is_left_out(self):
        self.git("checkout", "-q", "-b", "topic")
        self.commit("fix: on topic", signed=True)
        self.git("checkout", "-q", "main")
        self.commit("fix: on main, unsigned", signed=False)
        main_tip = self.git("rev-parse", "HEAD")
        self.git("checkout", "-q", "topic")
        self.git("merge", "-q", "--no-ff", "--no-edit", "main")
        # The stale base the event names, plus main as it is now: main's own commits aren't the PR's.
        found = self.checked("topic", self.base, main_tip)
        self.assertEqual(set(found), {"fix: on topic", "Merge branch 'main' into topic"})
        self.assertTrue(all(why is None for why in found.values()))
        # With only the stale base, main's unsigned commit shows up, and the merge still passes.
        found = self.checked("topic", self.base)
        self.assertIn("no Signed-off-by", found["fix: on main, unsigned"])
        self.assertIsNone(found["Merge branch 'main' into topic"])

    def test_bots_are_skipped_by_their_noreply_address(self):
        bot = "49699333+dependabot[bot]@users.noreply.github.com"
        self.commit("chore: bump", signed=False, email=bot, name="dependabot[bot]")
        self.commit("fix: a name is not enough", signed=False, name="impostor[bot]")
        found = self.checked("HEAD", self.base)
        self.assertIsNone(found["chore: bump"])
        self.assertIn("no Signed-off-by", found["fix: a name is not enough"])

    def test_an_option_is_not_a_revision(self):
        with self.assertRaises(ValueError):
            commits_from_git("--output=x", [self.base], self.repo)

    def test_a_message_keeps_its_lines(self):
        items = from_git_log("abc\n\nMe\nme@example.com\nMe\nme@example.com\nfix: a\n\nSigned-off-by: Me <me@example.com>\n\0")
        self.assertEqual(items[0]["parents"], [])
        self.assertIsNone(problem(items[0]))


if __name__ == "__main__":
    unittest.main()
