# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Fails if a pull request has a commit without a Developer Certificate of Origin
sign-off (.github/CONTRIBUTING.md).

    python3 dco_check.py --git HEAD BASE...   # every commit in HEAD that no BASE has
    python3 dco_check.py < commits.jsonl      # one JSON object a line, as the API gives

CI uses --git: it reads the commits from a full-history checkout with `git log`, so
a pull request of any size is checked whole. The pull request commits API stops at
250 commits. Both ways give `problem` the same shape: the API's."""
import json
import re
import subprocess
import sys

SIGN_OFF = re.compile(r"^Signed-off-by:\s*.+<([^<>\s]+)>\s*$", re.MULTILINE | re.IGNORECASE)
# The address GitHub gives a bot's commits, such as Dependabot's. The API names the
# account from this same address, so reading it here trusts nothing the API didn't.
BOT_EMAIL = re.compile(r"^\d+\+([^@\s]+\[bot\])@users\.noreply\.github\.com$", re.IGNORECASE)
FIELDS = 6  # sha, parents, author name and email, committer name and email; then the message


def problem(item):
    """Why this commit fails the check, or None if it passes."""
    # GitHub makes merge commits itself (Update branch), and bots certify nothing.
    if len(item.get("parents") or []) > 1:
        return None
    author = item.get("author") or {}
    if author.get("type") == "Bot" or str(author.get("login", "")).endswith("[bot]"):
        return None
    commit = item["commit"]
    signed = {email.lower() for email in SIGN_OFF.findall(commit["message"])}
    if not signed:
        return "has no Signed-off-by line"
    people = {commit[who]["email"].lower() for who in ("author", "committer")}
    if not signed & people:
        return f"is signed off by {', '.join(sorted(signed))}, not its author ({commit['author']['email']})"
    return None


def from_git_log(output):
    """Turns `git log -z` output in the format `commits_from_git` asks for into items
    shaped like the API's."""
    items = []
    for record in output.split("\0"):
        if not record.strip():
            continue
        parts = record.split("\n", FIELDS)
        if len(parts) < FIELDS:
            raise ValueError(f"unexpected git log record: {record[:80]!r}")
        sha, parents, author_name, author_email, committer_name, committer_email = parts[:FIELDS]
        message = parts[FIELDS] if len(parts) > FIELDS else ""
        bot = BOT_EMAIL.match(author_email)
        items.append(
            {
                "sha": sha,
                "parents": [{"sha": parent} for parent in parents.split()],
                "author": {"login": bot.group(1), "type": "Bot"} if bot else None,
                "commit": {
                    "message": message,
                    "author": {"name": author_name, "email": author_email},
                    "committer": {"name": committer_name, "email": committer_email},
                },
            }
        )
    return items


def commits_from_git(head, bases, cwd=None):
    """The commits reachable from `head` and from none of `bases`, oldest first."""
    for rev in (head, *bases):
        if not rev or rev.startswith("-"):
            raise ValueError(f"not a revision: {rev!r}")
    result = subprocess.run(
        [
            "git", "-c", "log.showSignature=false", "log", "-z", "--reverse", "--topo-order",
            "--no-color", "--format=%H%n%P%n%an%n%ae%n%cn%n%ce%n%B",
            "--end-of-options", head, *(f"^{base}" for base in bases),
        ],
        cwd=cwd,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError(result.stderr.decode("utf-8", "replace").strip())
    return from_git_log(result.stdout.decode("utf-8", "replace"))


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if argv and argv[0] == "--git":
        if len(argv) < 3:
            print("usage: dco_check.py --git HEAD BASE...", file=sys.stderr)
            return 2
        try:
            commits = commits_from_git(argv[1], argv[2:])
        except (RuntimeError, ValueError) as e:
            print(f"::error::Couldn't list the commits: {e}")
            return 1
    else:
        commits = [json.loads(line) for line in sys.stdin if line.strip()]
    if not commits:
        print("::error::Found no commits to check.")
        return 1
    failed = 0
    for item in commits:
        why = problem(item)
        if why:
            failed += 1
            subject = item["commit"]["message"].splitlines()[0] if item["commit"]["message"] else ""
            print(f"::error::{item['sha'][:7]} {why}: {subject}")
    if failed:
        print(
            f"{failed} of {len(commits)} commits need a sign-off. To add it to every commit "
            "on your branch and update the pull request:\n\n"
            "    git rebase --signoff origin/main\n"
            "    git push --force-with-lease\n\n"
            "What signing off means: see LICENSES/DCO.txt and .github/CONTRIBUTING.md."
        )
        return 1
    print(f"All {len(commits)} commits are signed off.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
