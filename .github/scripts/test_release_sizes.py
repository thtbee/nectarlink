# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import unittest

from release_sizes import compare, latest_two, report, sizes


def release(tag, published, assets, prerelease=False, draft=False):
    return {
        "tag_name": tag,
        "published_at": published,
        "prerelease": prerelease,
        "draft": draft,
        "assets": [{"name": name, "size": size} for name, size in assets.items()],
    }


class CompareTest(unittest.TestCase):
    def test_growth_over_the_limit_alerts(self):
        rows = compare({"a.exe": 100_000}, {"a.exe": 102_001})
        self.assertEqual(rows, [("a.exe", 100_000, 102_001, 0.02001, True)])

    def test_growth_up_to_the_limit_and_shrinking_dont(self):
        rows = compare({"a.exe": 100_000, "b.apk": 100}, {"a.exe": 102_000, "b.apk": 50})
        self.assertEqual([alert for *_, alert in rows], [False, False])
        self.assertEqual(rows[1][3], -0.5)

    def test_a_binary_in_one_release_only_has_no_change(self):
        rows = compare({"gone.deb": 5}, {"new.dmg": 7})
        self.assertEqual(rows, [("gone.deb", 5, None, None, False), ("new.dmg", None, 7, None, False)])


class ReleasesTest(unittest.TestCase):
    def test_names_lose_their_version_and_only_binaries_count(self):
        got = sizes(
            release(
                "v0.1.7",
                "2026-12-14T07:40:56Z",
                {
                    "Nectarlink-0.1.7-x64-setup.exe": 1,
                    "nectarlink_0.1.7_amd64.deb": 2,
                    "Nectarlink-0.1.7-android.apk": 3,
                    "Nectarlink-0.1.7-x86_64.AppImage.zsync": 4,
                    "SHA256SUMS.txt": 5,
                    "install.sh": 6,
                },
            )
        )
        self.assertEqual(
            got,
            {
                "Nectarlink-{version}-x64-setup.exe": 1,
                "nectarlink_{version}_amd64.deb": 2,
                "Nectarlink-{version}-android.apk": 3,
            },
        )

    def test_each_channel_takes_its_newest_two(self):
        releases = [
            release("v0.1.6", "2026-12-01T00:00:00Z", {}),
            release("v0.1.7", "2026-12-14T00:00:00Z", {}),
            release("v0.1.8", "2026-12-20T00:00:00Z", {}, draft=True),
            release("v0.1.7-nightly.10", "2026-12-12T00:00:00Z", {}, prerelease=True),
            release("v0.1.7-nightly.11", "2026-12-13T00:00:00Z", {}, prerelease=True),
            release("canary", "2026-12-19T00:00:00Z", {}, prerelease=True),
        ]
        self.assertEqual([r["tag_name"] for r in latest_two(releases, "release")], ["v0.1.7", "v0.1.6"])
        self.assertEqual(
            [r["tag_name"] for r in latest_two(releases, "nightly")], ["v0.1.7-nightly.11", "v0.1.7-nightly.10"]
        )
        self.assertEqual(latest_two(releases[:1], "release")[1], None)

    def test_the_report_warns_for_a_binary_grown_over_the_limit(self):
        releases = [
            release("v0.1.6", "2026-12-01T00:00:00Z", {"Nectarlink-0.1.6-android.apk": 1000, "Nectarlink-0.1.6-x64-setup.exe": 1000}),
            release("v0.1.7", "2026-12-14T00:00:00Z", {"Nectarlink-0.1.7-android.apk": 1030, "Nectarlink-0.1.7-x64-setup.exe": 1010}),
        ]
        summary, warnings = report(releases)
        self.assertEqual(len(warnings), 1)
        self.assertIn("Nectarlink-{version}-android.apk grew +3.0%", warnings[0])
        self.assertTrue(warnings[0].startswith("::warning "))
        self.assertIn("### Release: v0.1.7 against v0.1.6", summary)
        self.assertIn("Fewer than two published, nothing to compare.", summary)


if __name__ == "__main__":
    unittest.main()
