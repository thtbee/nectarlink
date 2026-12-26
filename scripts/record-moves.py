# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks the move commits of a refactor branch and the ports that follow main merges.

    python scripts/record-moves.py [--base main] [--write]   # vet the move commits
    python scripts/record-moves.py --count                   # commits by class
    python scripts/record-moves.py --ports                   # main changes to split files
    python scripts/record-moves.py --self-test

All three read `BASE..HEAD` on the branch's first-parent line (BASE is `main` unless
--base names another ref).

Moves: a move commit is one with a `Move-Check:` trailer. Each one is run through
scripts/move-check.py with the options its trailer names (only
`--allow-qstranslate CONTEXT`), on its own SHA. Only commits that say they are moves
and pass go on the list: move-check alone passes some changes that aren't moves, so
a passing diff without the trailer is never added. `style(...)` commits go on the list
too when every file they change is the same apart from whitespace and trailing commas
(a rustfmt re-wrap). The list prints in .git-blame-ignore-revs form; --write appends
the SHAs the file doesn't have yet. Fails if a declared move fails move-check, or if
scripts/move-check.py differs from BASE.

--count prints how many commits BASE..HEAD holds, merges and ports included, by class:
`merge`, `move`, `port` (`fix(port): ...` or a `Ported-From:` trailer), then the
conventional type of the subject (`refactor`, `style`, `chore`, `test`, ...). For
information: there is no cap.

--ports: for each merge of main into the branch, the files split on the branch before
it are the files a move commit removed lines from. Every main commit the merge brings
in (main's first-parent line) that touches one of them must be named by a
`Ported-From:` trailer on a later branch commit. Lists those commits and fails if one
isn't covered.
"""

import argparse
import os
import re
import shlex
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
MOVE_CHECK = os.path.join(HERE, "move-check.py")
CONVENTIONAL = re.compile(r"^(?P<type>[a-z0-9]+)(?:\((?P<scope>[^()]*)\))?!?: \S")
TRAILER = re.compile(r"^(?P<key>[A-Za-z0-9-]+):\s*(?P<value>.*)$")
SHA = re.compile(r"^[0-9a-f]{7,40}$")
FS, RS = "\x1f", "\x1e"


class GitError(Exception):
    pass


def git(cwd, *args, env=None, check=True):
    result = subprocess.run(["git", *args], cwd=cwd, capture_output=True, env=env)
    if check and result.returncode != 0:
        raise GitError(f"git {' '.join(args)}: {result.stderr.decode('utf-8', 'replace').strip()}")
    return result.stdout.decode("utf-8", "surrogateescape")


class Commit:
    def __init__(self, sha, parents, subject, trailers):
        self.sha = sha
        self.parents = parents
        self.subject = subject
        self.trailers = trailers  # list of (key lowercased, value)

    def trailer(self, key):
        return [value for k, value in self.trailers if k == key.lower()]

    @property
    def is_merge(self):
        return len(self.parents) > 1

    @property
    def conventional(self):
        match = CONVENTIONAL.match(self.subject)
        return (match.group("type"), match.group("scope") or "") if match else (None, "")

    @property
    def kind(self):
        """The commit's class for --count."""
        if self.is_merge:
            return "merge"
        if self.trailer("Move-Check"):
            return "move"
        kind, scope = self.conventional
        if (kind == "fix" and scope == "port") or self.trailer("Ported-From"):
            return "port"
        return kind or "non-conventional"


def parse_trailers(text):
    trailers = []
    for line in text.splitlines():
        match = TRAILER.match(line.strip())
        if match:
            trailers.append((match.group("key").lower(), match.group("value").strip()))
    return trailers


def branch_commits(cwd, base, head="HEAD"):
    """The branch's own commits, oldest first: its first-parent line, minus BASE."""
    out = git(
        cwd, "log", "--first-parent", "--reverse", "--no-color",
        f"--format=%H{FS}%P{FS}%s{FS}%(trailers:only,unfold){RS}", head, f"^{base}", "--",
    )
    commits = []
    for record in out.split(RS):
        record = record.strip("\n")
        if not record:
            continue
        sha, parents, subject, trailers = record.split(FS)
        commits.append(Commit(sha, parents.split(), subject, parse_trailers(trailers)))
    return commits


def move_check_args(commit):
    """The options of the commit's Move-Check trailer, checked; raises ValueError."""
    values = commit.trailer("Move-Check")
    if len(values) != 1:
        raise ValueError(f"has {len(values)} Move-Check trailers, expected 1")
    words = shlex.split(values[0])
    try:
        start = next(i for i, w in enumerate(words) if w.replace("\\", "/").endswith("move-check.py")) + 1
    except StopIteration:
        raise ValueError(f"Move-Check trailer doesn't run move-check.py: {values[0]}") from None
    words = words[start:]
    options = []
    revs = []
    i = 0
    while i < len(words):
        if words[i] == "--allow-qstranslate" and i + 1 < len(words):
            options += ["--allow-qstranslate", words[i + 1]]
            i += 2
        elif words[i].startswith("--allow-qstranslate="):
            options += ["--allow-qstranslate", words[i].split("=", 1)[1]]
            i += 1
        elif words[i].startswith("-"):
            raise ValueError(f"Move-Check trailer has an option move-check moves don't use: {words[i]}")
        else:
            revs.append(words[i])
            i += 1
    if len(revs) > 1 or (revs and ".." in revs[0]):
        raise ValueError(f"Move-Check trailer must check the commit itself, not {revs}")
    return options


def run_move_check(cwd, sha, options, move_check=MOVE_CHECK):
    result = subprocess.run(
        [sys.executable, move_check, sha, *options], cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    return result.returncode, (result.stdout + result.stderr).strip()


def squeezed(data):
    """File text with all whitespace and trailing commas gone: what rustfmt can't change."""
    text = re.sub(r"\s+", "", data.decode("utf-8", "surrogateescape"))
    return re.sub(r",(?=[)\]}>])", "", text)


def whitespace_only(cwd, commit):
    parent = commit.parents[0]
    out = git(cwd, "diff", "--no-renames", "--name-status", "-z", parent, commit.sha)
    fields = [f for f in out.split("\0") if f]
    if not fields:
        return False
    for status, path in zip(fields[0::2], fields[1::2]):
        if status != "M":
            return False
        before = subprocess.run(["git", "show", f"{parent}:{path}"], cwd=cwd, capture_output=True).stdout
        after = subprocess.run(["git", "show", f"{commit.sha}:{path}"], cwd=cwd, capture_output=True).stdout
        if squeezed(before) != squeezed(after):
            return False
    return True


def vet_moves(cwd, commits, move_check=MOVE_CHECK, out=sys.stdout):
    """Returns (vetted commits, failures)."""
    vetted, failures = [], []
    for commit in commits:
        if commit.is_merge:
            continue
        if commit.trailer("Move-Check"):
            try:
                options = move_check_args(commit)
            except ValueError as e:
                failures.append((commit, str(e)))
                print(f"FAIL {commit.sha[:10]} {commit.subject}: {e}", file=out)
                continue
            code, output = run_move_check(cwd, commit.sha, options, move_check)
            if code == 0:
                vetted.append(commit)
                print(f"ok   {commit.sha[:10]} {commit.subject}", file=out)
            else:
                failures.append((commit, output))
                print(f"FAIL {commit.sha[:10]} {commit.subject}\n{indent(output)}", file=out)
        elif commit.conventional[0] == "style":
            if whitespace_only(cwd, commit):
                vetted.append(commit)
                print(f"ok   {commit.sha[:10]} {commit.subject} (whitespace only)", file=out)
            else:
                print(f"skip {commit.sha[:10]} {commit.subject} (changes more than whitespace)", file=out)
    return vetted, failures


def indent(text):
    return "\n".join("    " + line for line in text.splitlines())


def ignore_block(commits, existing=""):
    """The .git-blame-ignore-revs lines for these commits, without SHAs already there."""
    have = set(re.findall(r"^[0-9a-f]{40}$", existing, re.MULTILINE))
    lines = []
    for commit in commits:
        if commit.sha not in have:
            lines += [f"# {commit.subject}", commit.sha]
    return "\n".join(lines) + ("\n" if lines else "")


def count(commits, out=sys.stdout):
    by_kind = {}
    for commit in commits:
        by_kind[commit.kind] = by_kind.get(commit.kind, 0) + 1
    order = ["merge", "move", "port"]
    print(f"{len(commits)} commits", file=out)
    for kind in order + sorted(k for k in by_kind if k not in order):
        if kind in by_kind:
            print(f"  {kind:<18}{by_kind[kind]:>5}", file=out)
    for commit in commits:
        if commit.kind == "non-conventional":
            print(f"  not conventional: {commit.sha[:10]} {commit.subject}", file=out)
    return by_kind


def removed_paths(cwd, commit):
    """Files the commit removed lines from (the sources of a split)."""
    out = git(cwd, "diff", "--no-renames", "--numstat", "-z", commit.parents[0], commit.sha)
    paths = set()
    for entry in out.split("\0"):
        parts = entry.split("\t")
        if len(parts) == 3 and parts[1] != "0":
            paths.add(parts[2])
    return paths


def resolve(cwd, rev):
    return git(cwd, "rev-parse", "--verify", "--quiet", f"{rev}^{{commit}}", check=False).strip()


def check_ports(cwd, base, commits, out=sys.stdout):
    """Returns the list of (merge, main commit, paths) that no Ported-From covers."""
    split = set()
    ported = set()
    for commit in commits:
        for value in commit.trailer("Ported-From"):
            word = value.split()[0] if value.split() else ""
            full = resolve(cwd, word) if SHA.match(word) else ""
            if full:
                ported.add(full)
            else:
                print(f"warn {commit.sha[:10]} names a Ported-From that isn't a commit here: {value}", file=out)
    missing = []
    merges = 0
    for commit in commits:
        if commit.trailer("Move-Check"):
            split |= removed_paths(cwd, commit)
            continue
        if not commit.is_merge:
            continue
        theirs = commit.parents[1]
        if subprocess.run(["git", "merge-base", "--is-ancestor", theirs, base], cwd=cwd).returncode != 0:
            continue  # not a merge from main
        merges += 1
        log = git(
            cwd, "log", "--first-parent", "--reverse", "--no-color", "--diff-merges=first-parent",
            "--name-only", f"--format={RS}%H{FS}%s", theirs, f"^{commit.parents[0]}", "--",
        )
        touching = []
        for record in log.split(RS):
            if not record.strip():
                continue
            head, _, names = record.partition("\n")
            sha, subject = head.split(FS, 1)
            paths = sorted(p for p in names.splitlines() if p in split)
            if paths:
                touching.append((sha, subject, paths))
        print(f"merge {commit.sha[:10]} {commit.subject}: {len(touching)} main commit(s) touch split files", file=out)
        for sha, subject, paths in touching:
            covered = sha in ported
            print(f"  {'ported ' if covered else 'MISSING'} {sha[:10]} {subject} ({', '.join(paths)})", file=out)
            if not covered:
                missing.append((commit.sha, sha, paths))
    if not merges:
        print("no merges from main on the branch", file=out)
    return missing


def same_as_base(cwd, base, path="scripts/move-check.py"):
    return subprocess.run(["git", "diff", "--quiet", base, "HEAD", "--", path], cwd=cwd).returncode == 0


def main(argv=None):
    parser = argparse.ArgumentParser(description="Vet move commits, count commits, check ports (see the top of this file).")
    parser.add_argument("--base", default="main", help="the branch the work merges into (default: main)")
    parser.add_argument("--count", action="store_true", help="print the commit count by class")
    parser.add_argument("--ports", action="store_true", help="check Ported-From coverage of main merges")
    parser.add_argument("--write", action="store_true", help="append the vetted moves to .git-blame-ignore-revs")
    parser.add_argument("--self-test", action="store_true", help="check this script in a throwaway repository")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    cwd = git(os.getcwd(), "rev-parse", "--show-toplevel").strip()
    try:
        commits = branch_commits(cwd, args.base)
        if args.count:
            count(commits)
        if args.ports:
            missing = check_ports(cwd, args.base, commits)
            if missing:
                print(f"FAIL: {len(missing)} main commit(s) touch split files with no Ported-From trailer.")
                return 1
            print("OK: every main change to a split file is ported.")
        if args.count or args.ports:
            return 0
        if not same_as_base(cwd, args.base):
            print(f"FAIL: scripts/move-check.py differs from {args.base}; it must stay byte-identical.")
            return 1
        vetted, failures = vet_moves(cwd, commits)
        path = os.path.join(cwd, ".git-blame-ignore-revs")
        existing = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
        block = ignore_block(vetted, existing)
        if failures:
            print(f"FAIL: {len(failures)} declared move(s) fail; nothing written.")
            return 1
        if args.write:
            if block:
                with open(path, "a", encoding="utf-8", newline="\n") as f:
                    f.write(("\n" if existing and not existing.endswith("\n\n") else "") + block)
            print(f"Wrote {block.count(chr(10)) // 2} commit(s) to .git-blame-ignore-revs.")
        else:
            print("\n" + (block or "# nothing new to add\n"), end="")
        return 0
    except GitError as e:
        print(f"record-moves: {e}", file=sys.stderr)
        return 2


# ---- self-test -------------------------------------------------------------

LIB = """\
// SPDX-License-Identifier: MPL-2.0
pub fn one() -> u32 {
    1
}

pub fn two() -> u32 {
    2
}
"""


def self_test():
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
        env.pop(name, None)
    env.update(GIT_AUTHOR_NAME="Me", GIT_AUTHOR_EMAIL="me@example.com", GIT_COMMITTER_NAME="Me", GIT_COMMITTER_EMAIL="me@example.com")
    failures = []

    def expect(name, ok):
        print(f"{'ok  ' if ok else 'FAIL'} {name}")
        if not ok:
            failures.append(name)

    with tempfile.TemporaryDirectory() as repo:
        def run(*args):
            return git(repo, *args, env=env)

        def write(path, content):
            full = os.path.join(repo, path)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w", encoding="utf-8", newline="\n") as f:
                f.write(content)

        def commit(message, *paths):
            run("add", "-A", *paths) if paths else run("add", "-A")
            run("commit", "-q", "--allow-empty", "-m", message)
            return run("rev-parse", "HEAD").strip()

        run("init", "-q", "-b", "main")
        run("config", "core.autocrlf", "false")
        write("src/lib.rs", LIB)
        write("README.md", "hello\n")
        commit("chore: base\n\nSigned-off-by: Me <me@example.com>")
        run("checkout", "-q", "-b", "refactor")
        # A pure move: `two` goes to src/two.rs.
        write("src/lib.rs", LIB.replace("\npub fn two() -> u32 {\n    2\n}\n", "") + "mod two;\n")
        write("src/two.rs", "// SPDX-License-Identifier: MPL-2.0\npub fn two() -> u32 {\n    2\n}\n")
        good = commit("refactor(core): split lib.rs into two.rs\n\nMove-Check: python scripts/move-check.py HEAD\nSigned-off-by: Me <me@example.com>")
        # A rustfmt-like change and a style commit that changes code.
        write("src/two.rs", "// SPDX-License-Identifier: MPL-2.0\npub fn two() -> u32 { 2 }\n")
        style_ok = commit("style(core): rustfmt after lib.rs split\n\nSigned-off-by: Me <me@example.com>")
        write("src/two.rs", "// SPDX-License-Identifier: MPL-2.0\npub fn two() -> u32 { 3 }\n")
        style_bad = commit("style(core): not only whitespace\n\nSigned-off-by: Me <me@example.com>")
        untidy = commit("tidy things\n\nSigned-off-by: Me <me@example.com>")
        # main moves on: one change to the split file, one elsewhere.
        run("checkout", "-q", "main")
        write("src/lib.rs", LIB.replace("    1\n", "    10\n"))
        main_fix = commit("fix(core): one is ten\n\nSigned-off-by: Me <me@example.com>")
        write("README.md", "hello there\n")
        main_doc = commit("docs: greet\n\nSigned-off-by: Me <me@example.com>")
        run("checkout", "-q", "refactor")
        run("merge", "-q", "--no-ff", "--no-edit", "-s", "ours", "main")

        commits = branch_commits(repo, "main")
        expect("the branch's own commits, merges included", [c.sha for c in commits][:4] == [good, style_ok, style_bad, untidy] and len(commits) == 5)
        sink = open(os.devnull, "w")
        kinds = count(commits, out=sink)
        expect("count by class", kinds == {"move": 1, "style": 2, "non-conventional": 1, "merge": 1})

        vetted, bad = vet_moves(repo, commits, out=sink)
        expect("a declared pure move and a whitespace-only style commit are vetted", [c.sha for c in vetted] == [good, style_ok] and not bad)
        block = ignore_block(vetted, f"# old\n{good}\n")
        expect("SHAs already in the file are left out", block == f"# style(core): rustfmt after lib.rs split\n{style_ok}\n")

        missing = check_ports(repo, "main", commits, out=sink)
        expect("a main change to a split file needs a port", [m[1] for m in missing] == [main_fix])
        expect("a main change elsewhere doesn't", main_doc not in [m[1] for m in missing])

        write("src/lib.rs", open(os.path.join(repo, "src/lib.rs"), encoding="utf-8").read().replace("    1\n", "    10\n"))
        commit(f"fix(port): one is ten (from {main_fix[:9]})\n\nPorted-From: {main_fix[:9]}\nSigned-off-by: Me <me@example.com>")
        commits = branch_commits(repo, "main")
        expect("a Ported-From trailer covers it", check_ports(repo, "main", commits, out=sink) == [])
        expect("the port counts as a port", count(commits, out=sink).get("port") == 1)

        # A commit that says it's a move but edits a line fails, and so does a wrong trailer.
        write("src/three.rs", "// SPDX-License-Identifier: MPL-2.0\npub fn two() -> u32 { 4 }\n")
        write("src/two.rs", "")
        fake = commit("refactor(core): split two.rs into three.rs\n\nMove-Check: python scripts/move-check.py HEAD\nSigned-off-by: Me <me@example.com>")
        commits = branch_commits(repo, "main")
        vetted, bad = vet_moves(repo, commits, out=sink)
        expect("a declared move that edits code fails", [c.sha for c, _ in bad] == [fake])
        odd = Commit("x", ["y"], "refactor: x", [("move-check", "python scripts/move-check.py main..HEAD")])
        try:
            move_check_args(odd)
            expect("a Move-Check trailer over a range is refused", False)
        except ValueError:
            expect("a Move-Check trailer over a range is refused", True)
        qml = Commit("x", ["y"], "refactor: x", [("move-check", "python scripts/move-check.py --allow-qstranslate SettingsPage HEAD")])
        expect("--allow-qstranslate is passed on", move_check_args(qml) == ["--allow-qstranslate", "SettingsPage"])
        sink.close()
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
