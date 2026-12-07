# SPDX-License-Identifier: GPL-3.0-or-later
"""Removes "paste this into PowerShell" malware from issues and Discussions.

Accounts post comments on bug reports telling people to paste a command that
downloads and runs a program (2026-12-07: `iex (irm ...)` from a look-alike
"cache" site, twice in one day). This runs on every new or edited comment,
issue and discussion comment from someone outside the project. When the text
carries a download-and-run command, the comment is deleted and a warning is
posted once in the thread, so nobody who reads it later runs it.

Only commands that fetch code from the network and run it are matched: the
pair of a PowerShell run (`iex`, `Invoke-Expression`) with a download (`irm`,
`iwr`, `DownloadString` ...), an encoded PowerShell command, `mshta` with a URL,
and the `certutil`/`bitsadmin` download tricks. Owners, members and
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
    "**Warning:** a comment here, now deleted, told people to paste a command that downloads "
    "and runs a program from the internet. It was malware and has nothing to do with NectarLink, "
    "which never asks you to run commands like that. If you ran it, disconnect the PC from the "
    "network, run a full Microsoft Defender offline scan, and change your important passwords "
    "from another device.\n\n" + MARKER
)

# Invisible characters that can split a word so a simple search misses it.
_INVISIBLE = dict.fromkeys(map(ord, "​‌‍⁠﻿­"), None)

_RUN = re.compile(r"(?<![\w-])(iex|invoke-expression)(?![\w-])", re.I)
_FETCH = re.compile(
    r"(?<![\w-])(irm|iwr|invoke-restmethod|invoke-webrequest|start-bitstransfer)(?![\w-])"
    r"|downloadstring|downloaddata|net\.webclient|system\.net\.http",
    re.I,
)
_ENCODED = re.compile(
    r"powershell(?:\.exe)?\b[^\n]{0,200}?\s-(?:e|ec|enc|encodedcommand)\s+[A-Za-z0-9+/=]{40,}", re.I
)
_MSHTA = re.compile(r"(?<![\w-])mshta(?:\.exe)?\s+[\"']?(?:https?:|\\\\)", re.I)
_CERTUTIL = re.compile(r"(?<![\w-])certutil(?:\.exe)?\b[^\n]{0,200}?-urlcache", re.I)
_BITSADMIN = re.compile(r"(?<![\w-])bitsadmin(?:\.exe)?\b[^\n]{0,200}?/transfer", re.I)


def _plain(text):
    text = unicodedata.normalize("NFKC", text or "").translate(_INVISIBLE)
    # PowerShell ignores backtick escapes inside words (i`ex): drop them.
    return re.sub(r"`(?=\w)", "", text)


def is_malicious(text):
    """Whether `text` carries a command that downloads code and runs it."""
    plain = _plain(text)
    if _RUN.search(plain) and _FETCH.search(plain):
        return True
    return any(p.search(plain) for p in (_ENCODED, _MSHTA, _CERTUTIL, _BITSADMIN))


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


def _warned_issue(repo, number):
    out = _gh(f"repos/{repo}/issues/{number}/comments", "--paginate", "--jq", ".[].body")
    return MARKER in out


def _handle_issue_comment(repo, event):
    comment, issue = event["comment"], event["issue"]
    _gh("-X", "DELETE", f"repos/{repo}/issues/comments/{comment['id']}")
    if not _warned_issue(repo, issue["number"]):
        _gh(f"repos/{repo}/issues/{issue['number']}/comments", "--input", "-", payload={"body": WARNING})


def _handle_issue(repo, event):
    issue = event["issue"]
    body = "This issue's text was removed because it told people to run a download-and-run command.\n\n" + WARNING
    _gh("-X", "PATCH", f"repos/{repo}/issues/{issue['number']}", "--input", "-",
        payload={"body": body, "state": "closed", "state_reason": "not_planned"})


def _handle_discussion_comment(repo, event):
    comment, discussion = event["comment"], event["discussion"]
    _graphql("mutation($id:ID!){deleteDiscussionComment(input:{id:$id}){clientMutationId}}",
             id=comment["node_id"])
    owner, name = repo.split("/")
    found = _graphql(
        "query($o:String!,$n:String!,$d:Int!){repository(owner:$o,name:$n){discussion(number:$d)"
        "{comments(last:100){nodes{body}}}}}", o=owner, n=name, d=discussion["number"])
    bodies = [c["body"] for c in found["data"]["repository"]["discussion"]["comments"]["nodes"]]
    if not any(MARKER in b for b in bodies):
        _graphql("mutation($d:ID!,$b:String!){addDiscussionComment(input:{discussionId:$d,body:$b})"
                 "{clientMutationId}}", d=discussion["node_id"], b=WARNING)


def main():
    name = os.environ["GITHUB_EVENT_NAME"]
    repo = os.environ["GITHUB_REPOSITORY"]
    with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as f:
        event = json.load(f)
    if name in ("issue_comment", "discussion_comment"):
        item = event["comment"]
    elif name == "issues":
        item = event["issue"]
    else:
        return 0
    if _trusted(item.get("user"), item.get("author_association")):
        return 0
    text = item.get("body") or ""
    if name == "issues":
        text = (item.get("title") or "") + "\n" + text
    if not is_malicious(text):
        return 0
    login = (item.get("user") or {}).get("login", "?")
    print(f"removing a download-and-run command posted by {login}")
    if name == "issue_comment":
        _handle_issue_comment(repo, event)
    elif name == "discussion_comment":
        _handle_discussion_comment(repo, event)
    else:
        _handle_issue(repo, event)
    return 0


if __name__ == "__main__":
    sys.exit(main())
