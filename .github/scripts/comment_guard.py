# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Removes "paste this into PowerShell" malware from issues and Discussions.

Accounts post comments on bug reports telling people to paste a command that
downloads and runs a program (2026-12-07: `iex (irm ...)` from a look-alike
"cache" site, twice in one day). This runs on every new or edited comment,
issue, pull request and Discussion from someone outside the project. When the
text carries a download-and-run command, a comment is deleted, an issue, pull
request or Discussion loses its text (and its title, when the command is in
it), and a warning is posted once in the thread, so nobody who reads it later
runs it. What was removed is kept in the run's summary, in case it was an
honest report. (Comments on a pull request's
lines aren't covered: for a fork's pull request their event can't change
anything.)

Only commands that fetch code from the network and run it are matched: a
PowerShell run (`iex`, `Invoke-Expression`, a script block) with a download
(`irm`, `iwr`, `DownloadString` ...), an encoded PowerShell command, `mshta` or
`msiexec` with a URL, the `certutil`/`bitsadmin` download tricks, a download
piped into a shell, and a program downloaded and started in one line. The
well-known installers in _KNOWN are let through. Owners, members and
collaborators are never touched, nor are bots, except the app's report
service: what it posts is text people wrote in the app.
"""

import json
import os
import re
import subprocess
import sys
import unicodedata

TRUSTED = {"OWNER", "MEMBER", "COLLABORATOR"}
# The report service posts what people write in the app, so it's checked.
CHECKED_BOTS = {"nectarlink-reports[bot]"}
MARKER = "<!-- comment-guard -->"
WARNING = (
    "**Warning:** a text here, now removed, told people to paste a command that downloads "
    "and runs a program from the internet. It looked like malware and has nothing to do with NectarLink, "
    "which never asks you to run commands like that. If you ran it, disconnect the PC from the "
    "network, run a full Microsoft Defender offline scan, and change your important passwords "
    "from another device.\n\n" + MARKER
)

# Invisible characters that can split a word so a simple search misses it.
_INVISIBLE = dict.fromkeys(map(ord, "​‌‍⁠﻿­"), None)

# Installers people quote in honest reports, by their exact address. Ours has two: the
# repository was thtbee's before it was offhive's, and the old one still works.
_KNOWN = re.compile(
    r"(?<![\w-])(?:irm|iwr|invoke-restmethod|invoke-webrequest|curl|wget)(?:\s+-[-\w]+)*\s+[\"'(]*(?:https?://)?"
    r"(?:get\.scoop\.sh|sh\.rustup\.rs|nixos\.org/nix/install|get\.docker\.com"
    r"|raw\.githubusercontent\.com/homebrew/install/head/install\.sh"
    r"|raw\.githubusercontent\.com/(?:thtbee|offhive)/nectarlink/main/desktop/packaging/linux/install\.sh"
    r"|github\.com/(?:thtbee|offhive)/nectarlink/releases/latest/download/install\.sh"
    r"|downloads\.nectarlink\.org/(?:v[0-9.]+(?:-nightly\.[0-9]+)?/)?install\.sh)(?=[\s\"'`)|;]|$)(?![^\n|;]*https?:)",
    re.I,
)
_RUN = re.compile(r"(?<![\w-])(iex|invoke-expression)(?![\w-])|\[scriptblock\]\s*::\s*create", re.I)
_FETCH = re.compile(
    r"(?<![\w-])(irm|iwr|invoke-restmethod|invoke-webrequest|start-bitstransfer)(?![\w-])"
    r"|downloadstring|downloaddata|net\.webclient|system\.net\.http",
    re.I,
)
# PowerShell takes -EncodedCommand under any unambiguous prefix (-en, -enco,
# ...), and with a slash from cmd (/enc), not only -e, -ec and -enc. The
# flag and the value can also be quoted: powershell -enc "...".
_ENCODED = re.compile(
    r"(?<![\w-])(?:powershell|pwsh)(?:\.exe)?(?![\w.-])[^\n]{0,200}?\s+[\"']?[-/]"
    r"(?:e|ec|en(?:c(?:o(?:d(?:e(?:d(?:c(?:o(?:m(?:m(?:a(?:n(?:d)?)?)?)?)?)?)?)?)?)?)?)?)"
    r"[\"']?\s+[\"']?[A-Za-z0-9+/=]{40,}",
    re.I,
)
_MSHTA = re.compile(r"(?<![\w-])mshta(?:\.exe)?\s+[\"']?(?:https?:|\\\\)", re.I)
_MSIEXEC = re.compile(r"(?<![\w-])msiexec(?:\.exe)?\b[^\n]{0,80}?\s[\"']?https?:", re.I)
_PIPED = re.compile(
    r"(?<![\w-])(?:curl|wget)\b[^\n|]{0,300}\|\s*(?:sudo\s+(?:-[-\w=]+\s+)*)?(?:ba|z|da)?sh(?![\w-])"
    # bash -c "$(curl ...)", bash <(curl ...)
    r"|(?<![\w-])(?:ba|z|da)?sh\b[^\n]{0,80}?[$<]\(\s*(?:curl|wget)(?![\w-])",
    re.I,
)
# curl -o a.exe ... && a.exe
_SAVED = re.compile(
    r"(?<![\w-])(?:curl|wget|irm|iwr|invoke-restmethod|invoke-webrequest)(?:\.exe)?\b[^\n]{0,300}?"
    r"\s-(?:o|outfile|-output)\s+[\"']?(?:[^\s\"']*[\\/])?([\w.-]+\.(?:exe|msi|bat|cmd|ps1|scr|vbs))\b"
    r"[^\n]{0,300}?[;&][^\n]{0,100}?\1",
    re.I,
)
_CERTUTIL = re.compile(r"(?<![\w-])certutil(?:\.exe)?\b[^\n]{0,200}?-urlcache", re.I)
_BITSADMIN = re.compile(r"(?<![\w-])bitsadmin(?:\.exe)?\b[^\n]{0,200}?/transfer", re.I)


def _plain(text):
    text = unicodedata.normalize("NFKC", text or "").translate(_INVISIBLE)
    # PowerShell ignores backtick escapes inside words (i`ex): drop them.
    return re.sub(r"`(?=\w)", "", text)


def is_malicious(text):
    """Whether `text` carries a command that downloads code and runs it."""
    plain = _KNOWN.sub("", _plain(text))
    if _RUN.search(plain) and _FETCH.search(plain):
        return True
    return any(p.search(plain) for p in (_ENCODED, _MSHTA, _MSIEXEC, _PIPED, _SAVED, _CERTUTIL, _BITSADMIN))


def _trusted(author, association):
    author = author or {}
    if author.get("type") == "Bot":
        return author.get("login") not in CHECKED_BOTS
    return (association or "").upper() in TRUSTED


def _gh(*args, payload=None):
    cmd = ["gh", "api", *args]
    return subprocess.run(
        cmd, input=json.dumps(payload) if payload is not None else None,
        capture_output=True, text=True, check=True,
    ).stdout


def _graphql(query, **variables):
    return json.loads(_gh("graphql", "--input", "-", payload={"query": query, "variables": variables}))


def _keep_copy(login, text):
    """Puts what's about to be removed into the run's summary, as plain text."""
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return
    fence = "`" * max(3, 1 + max(map(len, re.findall(r"`+", text)), default=0))
    with open(path, "a", encoding="utf-8") as f:
        f.write(f"Removed, posted by `{login}`. Don't run anything in it.\n\n"
                f"{fence}text\n{text.replace('://', '[:]//')}\n{fence}\n")


def _warned_issue(repo, number):
    # Only our own warning counts: anyone can write the marker.
    out = _gh(f"repos/{repo}/issues/{number}/comments", "--paginate",
              "--jq", '.[] | select(.user.login == "github-actions[bot]") | .body')
    return MARKER in out


def _handle_issue_comment(repo, event):
    comment, issue = event["comment"], event["issue"]
    _gh("-X", "DELETE", f"repos/{repo}/issues/comments/{comment['id']}")
    if not _warned_issue(repo, issue["number"]):
        _gh(f"repos/{repo}/issues/{issue['number']}/comments", "--input", "-", payload={"body": WARNING})


def _removed(what):
    return f"This {what}'s text was removed because it told people to run a download-and-run command.\n\n" + WARNING


def _cleaned(item, what):
    """What `item` says from now on: its text goes, its title only when the command is in it."""
    clean = {"body": _removed(what)}
    if is_malicious(item.get("title")):
        clean["title"] = f"{what[0].upper()}{what[1:]} title removed"
    return clean


def _handle_pull_request(repo, event):
    # Not closed: the change itself may be fine.
    pull = event["pull_request"]
    _gh("-X", "PATCH", f"repos/{repo}/pulls/{pull['number']}", "--input", "-",
        payload=_cleaned(pull, "pull request"))


def _handle_discussion(repo, event):
    discussion = event["discussion"]
    clean = _cleaned(discussion, "Discussion")
    _graphql("mutation($id:ID!,$b:String!,$t:String){updateDiscussion(input:{discussionId:$id,body:$b,title:$t})"
             "{clientMutationId}}",
             id=discussion["node_id"], b=clean["body"], t=clean.get("title", discussion.get("title")))


def _handle_issue(repo, event):
    issue = event["issue"]
    _gh("-X", "PATCH", f"repos/{repo}/issues/{issue['number']}", "--input", "-",
        payload={**_cleaned(issue, "issue"), "state": "closed", "state_reason": "not_planned"})


def _handle_discussion_comment(repo, event):
    comment, discussion = event["comment"], event["discussion"]
    _graphql("mutation($id:ID!){deleteDiscussionComment(input:{id:$id}){clientMutationId}}",
             id=comment["node_id"])
    owner, name = repo.split("/")
    found = _graphql(
        "query($o:String!,$n:String!,$d:Int!){repository(owner:$o,name:$n){discussion(number:$d)"
        "{comments(last:100){nodes{body author{login}}}}}}", o=owner, n=name, d=discussion["number"])
    bodies = [c["body"] for c in found["data"]["repository"]["discussion"]["comments"]["nodes"]
              if (c["author"] or {}).get("login") == "github-actions"]
    if not any(MARKER in b for b in bodies):
        _graphql("mutation($d:ID!,$b:String!){addDiscussionComment(input:{discussionId:$d,body:$b})"
                 "{clientMutationId}}", d=discussion["node_id"], b=WARNING)


# For each event: the item in it that was written, and what removes its text.
EVENTS = {
    "issue_comment": ("comment", _handle_issue_comment),
    "discussion_comment": ("comment", _handle_discussion_comment),
    "issues": ("issue", _handle_issue),
    "pull_request_target": ("pull_request", _handle_pull_request),
    "discussion": ("discussion", _handle_discussion),
}


def main():
    name = os.environ["GITHUB_EVENT_NAME"]
    repo = os.environ["GITHUB_REPOSITORY"]
    if name not in EVENTS:
        return 0
    with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as f:
        event = json.load(f)
    key, handle = EVENTS[name]
    item = event[key]
    if _trusted(item.get("user"), item.get("author_association")):
        return 0
    text = item.get("body") or ""
    if key != "comment":
        text = (item.get("title") or "") + "\n" + text
    if not is_malicious(text):
        return 0
    login = (item.get("user") or {}).get("login", "?")
    print(f"removing a download-and-run command posted by {login}")
    _keep_copy(login, text)
    handle(repo, event)
    return 0


if __name__ == "__main__":
    sys.exit(main())
