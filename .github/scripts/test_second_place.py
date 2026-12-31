# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_second_place.py

Runs the script's own code against a stand-in for `aws` and `gh`, whose bucket is a dict."""

import contextlib
import hashlib
import importlib.util
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("second_place", HERE / "second-place.py")
second_place = importlib.util.module_from_spec(spec)
spec.loader.exec_module(second_place)

SECRETS = {"R2_ENDPOINT": "https://account.example", "R2_KEY_ID": "the-key-id", "R2_SECRET": "the-secret"}


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sums(files: dict[str, bytes]) -> dict[str, bytes]:
    """`files` with the list a release has of them."""
    return files | {"SHA256SUMS.txt": "".join(f"{digest(d)}  {n}\n" for n, d in files.items()).encode()}


def signed(channel: str, version: str, files: dict[str, bytes]) -> str:
    listed = [{"name": n, "url": "https://github.com/x", "sha256": digest(d), "size": len(d)} for n, d in files.items()]
    return json.dumps({"v": 1, "feed": json.dumps({"channel": channel, "version": version, "files": listed})})


class Cloud:
    """The bucket, and the release on GitHub."""

    def __init__(self, release: dict[str, bytes] | None = None) -> None:
        self.objects: dict[str, tuple[bytes, dict[str, str]]] = {}
        self.release = release or {}
        self.log: list[str] = []
        self.fails_at = ""
        self.commands: list[list[str]] = []

    def run(self, args, env=None, **_):
        self.commands.append(args)
        if args[0] == "gh":
            name = args[args.index("--pattern") + 1]
            if name not in self.release:
                return subprocess.CompletedProcess(args, 1, "", "no assets match")
            (Path(args[args.index("--dir") + 1]) / name).write_bytes(self.release[name])
            self.log.append(f"gh {name}")
            return subprocess.CompletedProcess(args, 0, "", "")
        assert args[:3] == ["aws", "--endpoint-url", SECRETS["R2_ENDPOINT"]]
        assert env["AWS_SECRET_ACCESS_KEY"] == SECRETS["R2_SECRET"] and "R2_SECRET" not in env
        ok, out, error = self.aws(args[3:])
        return subprocess.CompletedProcess(args, 0 if ok else 254, out, error)

    def aws(self, args):
        option = lambda name: args[args.index(name) + 1]  # noqa: E731
        inside = lambda place: place.removeprefix("s3://nectarlink-downloads/")  # noqa: E731
        if args[1] == "head-object":
            there = self.objects.get(option("--key"))
            if not there:
                return False, "", "An error occurred (404) when calling the HeadObject operation: Not Found"
            data, options = there
            meta = dict([options["--metadata"].split("=")])
            return True, json.dumps({"ContentLength": len(data), "Metadata": meta}), ""
        if args[1] == "list-objects-v2":
            folders = {k.split("/")[0] + "/" for k in self.objects if k.startswith("v") and "/" in k}
            return True, json.dumps({"CommonPrefixes": [{"Prefix": f} for f in sorted(folders)]}), ""
        if args[1] == "rm":
            assert "--recursive" in args and args[-1].endswith("/")
            for key in [k for k in self.objects if k.startswith(inside(args[-1]))]:
                del self.objects[key]
            self.log.append(f"rm {inside(args[-1])}")
            return True, "", ""
        assert args[:3] == ["s3", "cp", "--only-show-errors"], args
        source, to = args[3:5]
        if source.startswith("s3://") and to.startswith("s3://"):
            assert args[5:7] == ["--metadata-directive", "REPLACE"], args
            self.objects[inside(to)] = (self.objects[inside(source)][0], dict(zip(args[5::2], args[6::2])))
            self.log.append(f"copy {inside(source)} {inside(to)}")
            return True, "", ""
        if source.startswith("s3://"):
            Path(to).write_bytes(self.objects[inside(source)][0])
            return True, "", ""
        if self.fails_at and self.fails_at in to:
            return False, "", "upload failed: 100% of nothing\nAccessDenied"
        self.objects[inside(to)] = (Path(source).read_bytes(), dict(zip(args[5::2], args[6::2])))
        self.log.append(f"put {inside(to)}")
        return True, "", ""


class SecondPlace(unittest.TestCase):
    def go(self, cloud: Cloud, feed: str, files: dict[str, bytes] | None = None, secrets=SECRETS) -> tuple[int, str]:
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "feed.sig.json"
            path.write_text(feed, encoding="utf-8")
            argv = ["second-place.py", str(path)]
            if files is not None:
                (Path(folder) / "files").mkdir()
                for name, data in files.items():
                    (Path(folder) / "files" / name).write_bytes(data)
                argv += ["--files", str(Path(folder) / "files")]
            out = io.StringIO()
            env = {"PATH": "", "GITHUB_REPOSITORY": "thtbee/nectarlink", "AWS_PROFILE": "someone"} | secrets
            with (
                mock.patch.object(second_place.subprocess, "run", cloud.run),
                mock.patch.dict(second_place.os.environ, env, clear=True),
                mock.patch("sys.argv", argv),
                contextlib.redirect_stdout(out),
            ):
                code = second_place.main()
            self.assertNotIn("the-secret", out.getvalue())
            self.assertNotIn("the-key-id", out.getvalue())
            self.assertFalse(any("the-secret" in arg or "the-key-id" in arg for c in cloud.commands for arg in c))
            return code, out.getvalue()

    def test_the_files_go_first_and_then_the_feed(self):
        files = {"Nectarlink-0.1.8-x64-setup.exe": b"setup", "install.sh": b"sh"}
        cloud = Cloud()
        feed = signed("stable", "0.1.8", files)
        code, out = self.go(cloud, feed, sums(files) | {"notes.md": b"not in the feed"})
        self.assertEqual(code, 0, out)
        self.assertEqual(
            cloud.log,
            [
                "put v0.1.8/Nectarlink-0.1.8-x64-setup.exe",
                "put v0.1.8/install.sh",
                "put v0.1.8/SHA256SUMS.txt",
                "copy v0.1.8/install.sh install.sh",
                "put channels/stable.sig.json",
            ],
        )
        data, options = cloud.objects["v0.1.8/Nectarlink-0.1.8-x64-setup.exe"]
        self.assertEqual(data, b"setup")
        self.assertEqual(options["--content-type"], "application/vnd.microsoft.portable-executable")
        self.assertIn("immutable", options["--cache-control"])
        data, options = cloud.objects["channels/stable.sig.json"]
        self.assertEqual(data.decode(), feed)
        self.assertEqual(options["--content-type"], "application/json")
        self.assertEqual(options["--cache-control"], "public, max-age=300")

    def test_without_secrets_it_says_so_and_does_nothing(self):
        cloud = Cloud()
        code, out = self.go(cloud, signed("stable", "0.1.8", {"a.apk": b"a"}), secrets={})
        self.assertEqual((code, cloud.commands), (0, []))
        self.assertEqual(len(out.splitlines()), 1)
        # GitHub gives a secret that isn't there as an empty text.
        self.assertEqual(self.go(cloud, "", secrets=dict.fromkeys(SECRETS, ""))[0], 0)

    def test_with_only_some_secrets_it_fails(self):
        cloud = Cloud()
        code, out = self.go(cloud, "", secrets=SECRETS | {"R2_SECRET": ""})
        self.assertEqual((code, cloud.commands), (1, []))
        self.assertIn("::error::", out)
        self.assertIn("R2_SECRET not set", out)

    def test_a_version_is_published_again_from_its_release(self):
        files = {"a.apk": b"a", "b.exe": b"b"}
        cloud = Cloud(sums(files))
        feed = signed("nightly", "0.1.8-nightly.11", files)
        cloud.fails_at = "b.exe"
        code, out = self.go(cloud, feed)
        self.assertEqual(code, 1)
        self.assertEqual(len(out.splitlines()), 2, "the error is one line")
        self.assertNotIn("channels/nightly.sig.json", cloud.objects)
        cloud.fails_at, cloud.log = "", []
        self.assertEqual(self.go(cloud, feed)[0], 0)
        self.assertEqual(
            cloud.log,
            [
                "gh b.exe",
                "put v0.1.8-nightly.11/b.exe",
                "gh SHA256SUMS.txt",
                "put v0.1.8-nightly.11/SHA256SUMS.txt",
                "put channels/nightly.sig.json",
            ],
        )

    def test_only_the_file_the_feed_names_goes_up(self):
        feed = signed("stable", "0.1.8", {"a.apk": b"right"})
        cloud = Cloud()
        self.assertEqual(self.go(cloud, feed, {"a.apk": b"wrong"})[0], 1)
        self.assertEqual(cloud.objects, {})
        # Nor is another one under its name taken for it.
        cloud.objects["v0.1.8/a.apk"] = (b"wrong", {"--metadata": f"sha256={digest(b'wrong')}"})
        self.assertEqual(self.go(cloud, feed, {"a.apk": b"right"})[0], 1)
        self.assertNotIn("channels/stable.sig.json", cloud.objects)

    def test_a_list_of_sums_that_isnt_the_feeds_stops_it(self):
        files = {"a.apk": b"a", "b.exe": b"b"}
        for wrong in [sums({"a.apk": b"a"}), sums({"a.apk": b"a", "b.exe": b"other"}), {"SHA256SUMS.txt": b""}]:
            cloud = Cloud()
            self.assertEqual(self.go(cloud, signed("stable", "0.1.8", files), wrong | files)[0], 1)
            self.assertEqual(sorted(cloud.objects), ["v0.1.8/a.apk", "v0.1.8/b.exe"])

    def test_install_sh_keeps_its_address_for_releases_only(self):
        cloud = Cloud()
        for channel, version in [("stable", "0.1.8"), ("nightly", "0.1.9-nightly.1")]:
            files = {"install.sh": version.encode()}
            self.assertEqual(self.go(cloud, signed(channel, version, files), sums(files))[0], 0)
        data, options = cloud.objects["install.sh"]
        self.assertEqual(data, b"0.1.8")
        self.assertEqual(options["--content-type"], "text/x-shellscript")
        self.assertEqual(options["--cache-control"], "public, max-age=300")

    def test_feeds_that_arent_ours_are_refused(self):
        for channel, version, name in [
            ("stable", "0.1.8-nightly.1", "a.apk"),
            ("nightly", "0.1.8", "a.apk"),
            ("canary", "0.1.8", "a.apk"),
            ("stable", "0.1.8/..", "a.apk"),
            ("stable", "../channels", "a.apk"),
            ("stable", "0.1.8", "../a.apk"),
            ("stable", "0.1.8", "a..apk"),
        ]:
            cloud = Cloud()
            self.assertEqual(self.go(cloud, signed(channel, version, {name: b"a"}))[0], 1, (channel, version, name))
            self.assertEqual(cloud.commands, [])
        self.assertEqual(self.go(Cloud(), signed("stable", "0.1.8", {}))[0], 1)

    def test_older_versions_go_and_nothing_else(self):
        cloud = Cloud()
        there = ["0.1.6", "0.1.7", "0.1.10", "0.1.9", "0.1.8-nightly.9", "0.1.8-nightly.10", "0.1.11-nightly.2"]
        for version in there:
            cloud.objects[f"v{version}/a.apk"] = (b"a", {"--metadata": "sha256=x"})
        for other in ["vault/a", "v1/a", "v0.1.6-beta/a", "v0.1.6x/a", "v0.1.6", "notes/v0.1.6/a", "0.1.6/a"]:
            cloud.objects[other] = (b"mine", {"--metadata": "sha256=x"})
        # The stable feed was pointed back at 0.1.7: it stays while the feed names it.
        cloud.objects["channels/stable.sig.json"] = (
            signed("stable", "0.1.7", {"a.apk": b"a"}).encode(), {"--metadata": "sha256=x"})  # fmt: skip
        files = {"a.apk": b"new"}
        code, out = self.go(cloud, signed("nightly", "0.1.11-nightly.3", files), sums(files))
        self.assertEqual(code, 0, out)
        self.assertEqual(
            [line for line in cloud.log if line.startswith("rm")],
            ["rm v0.1.6/", "rm v0.1.8-nightly.10/", "rm v0.1.8-nightly.9/"],
        )
        self.assertEqual(sum(data == b"mine" for data, _ in cloud.objects.values()), 7)

    def test_nothing_goes_while_a_feed_there_cant_be_read(self):
        cloud = Cloud()
        for number in range(1, 6):
            cloud.objects[f"v0.1.8-nightly.{number}/a.apk"] = (b"a", {"--metadata": "sha256=x"})
        cloud.objects["channels/stable.sig.json"] = (b"<html>", {"--metadata": "sha256=x"})
        files = {"a.apk": b"new"}
        code, _ = self.go(cloud, signed("nightly", "0.1.8-nightly.6", files), sums(files))
        self.assertEqual(code, 1)
        self.assertFalse([line for line in cloud.log if line.startswith("rm")])

    def test_the_apps_ask_for_what_this_writes(self):
        root = HERE.parents[1]
        rust = (root / "desktop/update/src/second_place.rs").read_text(encoding="utf-8")
        kotlin = (root / "android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt").read_text(encoding="utf-8")
        for text in ("channels/{}.sig.json", "v{version}/{name}"):
            self.assertIn(text, rust)
        for text in ("channels/${channel.key}.sig.json", "v$version/$name"):
            self.assertIn(text, kotlin)


if __name__ == "__main__":
    unittest.main()
