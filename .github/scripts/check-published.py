#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that the apps get what was just published: reads the feed where they do, until it's
the one that was signed, and asks for every file it names, by its address and size.

    check-published.py <feed.sig.json> [--second]

GitHub serves a feed from its cache for five minutes, so that's how long the old one may
still come. With --second it does the same at the second place (second-place.py), where the
apps follow no redirect. Nothing is downloaded whole, and nothing is changed.
"""

import argparse
import json
import sys
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# Where the apps read them, and where those up to 0.1.9-nightly.1 do: the repository has moved.
FEEDS = (
    "https://raw.githubusercontent.com/offhive/nectarlink/channels/",
    "https://raw.githubusercontent.com/thtbee/nectarlink/channels/",
)
SECOND = "https://downloads.nectarlink.org/"
FEED_WITHIN = 10 * 60
LOOK_EVERY = 20
TRIES = 4


class Direct(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None


def ask(url: str, method: str, direct: bool) -> tuple[int, bytes]:
    """The size and (for GET) the text of what's at `url`."""
    request = urllib.request.Request(url, method=method, headers={"User-Agent": "Nectarlink release check"})
    opener = urllib.request.build_opener(*([Direct] if direct else []))
    try:
        with opener.open(request, timeout=30) as answer:
            return int(answer.headers.get("Content-Length") or -1), answer.read() if method == "GET" else b""
    except urllib.error.HTTPError as e:
        e.close()
        raise OSError(f"HTTP {e.code}") from None


def feed_arrives(url: str, signed: bytes, direct: bool) -> str | None:
    """None once `url` serves `signed`, or why it doesn't."""
    deadline = time.monotonic() + FEED_WITHIN
    while True:
        try:
            if ask(url, "GET", direct)[1] == signed:
                return None
            why = "still another feed"
        except OSError as e:
            why = str(e)
        if time.monotonic() >= deadline:
            return f"{url}: {why}"
        time.sleep(LOOK_EVERY)


def file_is_there(url: str, size: int, direct: bool) -> str | None:
    why = ""
    for round in range(TRIES):
        if round:
            time.sleep(5 * round)
        try:
            there = ask(url, "HEAD", direct)[0]
            if there == size:
                return None
            why = f"{there} bytes instead of {size}"
        except OSError as e:
            why = str(e)
    return f"{url}: {why}"


def problems(signed: bytes, second: bool) -> list[str]:
    feed = json.loads(json.loads(signed)["feed"])
    name = f"{feed['channel']}.sig.json"
    looks = [(feed_arrives, feeds + name, signed, False) for feeds in FEEDS]
    looks += [(file_is_there, f["url"], f["size"], False) for f in feed["files"]]
    if second:
        looks.append((feed_arrives, f"{SECOND}channels/{name}", signed, True))
        looks += [(file_is_there, f"{SECOND}v{feed['version']}/{f['name']}", f["size"], True) for f in feed["files"]]
    # Small requests, all at once: one slow way to a server holds up nothing else.
    with ThreadPoolExecutor(len(looks)) as pool:
        found = [p for p in pool.map(lambda look: look[0](*look[1:]), looks) if p]
    if not found:
        print(f"{feed['channel']} serves {feed['version']}, with all {len(feed['files'])} files{' at both places' if second else ''}")
    return found


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("feed", type=Path)
    parser.add_argument("--second", action="store_true")
    args = parser.parse_args()
    found = problems(args.feed.read_bytes(), args.second)
    for problem in found:
        print(f"::error::the apps don't get this: {problem}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
