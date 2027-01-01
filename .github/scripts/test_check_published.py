# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_check_published.py"""

import contextlib
import importlib.util
import io
import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("check_published", HERE / "check-published.py")
check_published = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_published)


class CheckPublished(unittest.TestCase):
    """Against a server of its own that has GitHub's addresses and the second place's."""

    def setUp(self):
        self.pages: dict[str, bytes | str] = {}
        pages = self.pages

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                page = pages.get(self.path)
                if isinstance(page, str):
                    self.send_response(302)
                    self.send_header("Location", page)
                    self.end_headers()
                    return
                self.send_response(200 if page is not None else 404)
                self.send_header("Content-Length", str(len(page or b"")))
                self.end_headers()
                if self.command == "GET":
                    self.wfile.write(page or b"")

            do_HEAD = do_GET

            def log_message(self, *_):
                pass

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.base = f"http://127.0.0.1:{server.server_port}"
        feed = {
            "channel": "stable",
            "version": "0.1.8",
            "files": [{"name": "app.apk", "url": f"{self.base}/github/app.apk", "size": 3}],
        }
        self.signed = json.dumps({"v": 1, "feed": json.dumps(feed)}).encode()
        # As GitHub does, its file is a redirect away.
        pages |= {
            "/new/stable.sig.json": self.signed,
            "/old/stable.sig.json": self.signed,
            "/github/app.apk": "/objects/1",
            "/objects/1": b"abc",
            "/second/channels/stable.sig.json": self.signed,
            "/second/v0.1.8/app.apk": b"abc",
        }

    def problems(self) -> list[str]:
        with (
            mock.patch.multiple(
                check_published, FEEDS=(f"{self.base}/new/", f"{self.base}/old/"), SECOND=f"{self.base}/second/",
                FEED_WITHIN=0.2, LOOK_EVERY=0.05, TRIES=1,
            ),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            return check_published.problems(self.signed, True)

    def test_all_of_it_is_there(self):
        self.assertEqual(self.problems(), [])

    def test_what_is_missing_or_wrong_is_named(self):
        for page, wrong in (
            ("/new/stable.sig.json", b"the one before"),
            ("/new/stable.sig.json", None),
            ("/old/stable.sig.json", b"the one before"),
            ("/old/stable.sig.json", None),
            ("/objects/1", None),
            ("/objects/1", b"ab"),
            ("/second/channels/stable.sig.json", b"the one before"),
            ("/second/v0.1.8/app.apk", None),
            ("/second/v0.1.8/app.apk", "/objects/1"),
        ):
            right = self.pages[page]
            if wrong is None:
                del self.pages[page]
            else:
                self.pages[page] = wrong
            found = self.problems()
            self.assertEqual(len(found), 1, (page, wrong, found))
            self.assertIn("/github/app.apk" if page == "/objects/1" else page, found[0])
            self.pages[page] = right


if __name__ == "__main__":
    unittest.main()
