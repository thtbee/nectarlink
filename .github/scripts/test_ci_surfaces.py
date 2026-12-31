# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from ci_surfaces import classify, is_docs, outputs

HERE = Path(__file__).resolve().parent


def pr(*paths, root=Path(".")):
    return classify(list(paths), "pull-request", root)


def ran(result):
    """The flags that are on, for short assertions."""
    return {k for k, v in result.items() if v is True}


class Modes(unittest.TestCase):
    def test_main_builds_everything_with_the_real_profile(self):
        result = classify(["desktop/app/src/main.rs"], "push")
        self.assertIn("macos_release", ran(result))
        self.assertNotIn("fast_profile", ran(result))
        self.assertEqual(len(result["core_os"]), 4)
        self.assertEqual(result["linux_arch"], ["x64", "arm64"])

    def test_docs_only_builds_nothing(self):
        for mode in ("push", "pull-request"):
            result = classify(["README.md", "docs/guide/a.md"], mode)
            self.assertEqual(ran(result), set())
            self.assertEqual(result["core_os"], [])

    def test_a_manual_run_builds_everything(self):
        self.assertEqual(len(classify([], "all")["core_os"]), 4)

    def test_an_empty_diff_builds_everything(self):
        self.assertEqual(len(pr()["core_os"]), 4)


class PullRequests(unittest.TestCase):
    def test_android_only(self):
        result = pr("android/app/src/main/kotlin/app/nectarlink/android/MainActivity.kt")
        self.assertEqual(ran(result), {"code", "android", "fast_profile"})
        self.assertEqual(result["core_os"], ["ubuntu-latest"])
        self.assertEqual(result["linux_arch"], [])

    def test_the_store_recipes_build_the_android_app(self):
        # The F-Droid recipe and the store texts go with the app's store builds.
        self.assertEqual(ran(pr("android/fdroid/app.nectarlink.yml")), {"code", "android", "fast_profile"})
        self.assertEqual(ran(pr("fastlane/metadata/android/en-US/full_description.txt")), {"code", "android", "fast_profile"})

    def test_the_play_builds_own_checks_run_when_it_changes(self):
        for path in (
            "android/app/src/play/AndroidManifest.xml",
            "android/app/src/storeUpdates/kotlin/app/nectarlink/android/ui/UpdateCard.kt",
            "android/app/src/main/AndroidManifest.xml",
            "android/app/build.gradle.kts",
            "android/gradle.properties",
            "android/gradle/libs.versions.toml",
            "android/app/proguard-rules.pro",
            "android/scripts/check-store-build.py",
        ):
            self.assertEqual(ran(pr(path)), {"code", "android", "play", "fast_profile"}, path)
        self.assertNotIn("play", ran(pr("android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt")))
        self.assertIn("play", ran(classify(["android/app/src/main/kotlin/A.kt"], "push")))

    def test_desktop_only(self):
        result = pr("desktop/app/qml/Home.qml")
        self.assertEqual(ran(result), {"code", "desktop", "fast_profile"})
        self.assertEqual(result["linux_arch"], ["x64"])

    def test_a_shared_core_crate_reaches_both_apps(self):
        result = pr("core/nectarlink-core/src/files.rs")
        self.assertTrue({"core", "desktop", "android"} <= ran(result))
        self.assertEqual(result["core_os"], ["ubuntu-latest", "windows-latest"])

    def test_feed_signature_reaches_both_apps(self):
        result = pr("core/nectarlink-feed-signature/src/lib.rs")
        self.assertTrue({"core", "desktop", "android"} <= ran(result))
        self.assertEqual(result["core_os"], ["ubuntu-latest", "windows-latest"])

    def test_ffi_reaches_android_not_desktop(self):
        result = pr("core/nectarlink-ffi/src/lib.rs")
        self.assertIn("android", ran(result))
        self.assertNotIn("desktop", ran(result))

    def test_the_iphone_app_builds_nothing_else(self):
        for path in ("ios/App/App/NectarLinkApp.swift", "ios/project.yml", "scripts/build-ios-core.sh",
                     ".github/workflows/ios.yml"):
            result = pr(path)
            self.assertEqual(ran(result), {"code", "ios", "fast_profile"}, path)
            self.assertEqual(result["core_os"], ["ubuntu-latest"], path)

    def test_what_the_iphone_app_links_and_tests_with_builds_it(self):
        for path in ("core/nectarlink-core/src/files.rs", "core/nectarlink-protocol/src/lib.rs",
                     "core/nectarlink-ffi/src/lib.rs", "core/nectarlink-cli/src/main.rs", "CHANGELOG.md",
                     "Cargo.lock", "third_party/netwatch/src/udp.rs"):
            self.assertIn("ios", ran(pr(path)), path)
        for path in ("core/nectarlink-mcp/src/lib.rs", "desktop/app/src/main.rs", "scripts/package.ps1",
                     "android/app/build.gradle.kts", "docs/design/palette.png"):
            self.assertNotIn("ios", ran(pr(path)), path)

    def test_mcp_reaches_desktop_not_android(self):
        result = pr("core/nectarlink-mcp/src/lib.rs")
        self.assertIn("desktop", ran(result))
        self.assertNotIn("android", ran(result))

    def test_cli_builds_the_arm64_tarball(self):
        result = pr("core/nectarlink-cli/src/main.rs")
        self.assertIn("ubuntu-24.04-arm", result["core_os"])
        self.assertNotIn("desktop", ran(result))

    def test_mac_code_runs_the_macos_release_build(self):
        for path in (
            "desktop/app/src/mac/share.rs",
            "desktop/app/cpp/mac_window.mm",
            "desktop/packaging/macos/build-dmg.sh",
            "desktop/vcam/macos/NectarLinkCamera/main.swift",
            "desktop/vcam/macos/HostApp.entitlements",
        ):
            self.assertIn("macos_release", ran(pr(path)), path)
        self.assertNotIn("macos_release", ran(pr("desktop/app/src/main.rs")))

    def test_linux_code_runs_arm64_and_the_linux_release_build(self):
        result = pr("desktop/app/src/linux/tray.rs")
        self.assertIn("linux_release", ran(result))
        self.assertEqual(result["linux_arch"], ["x64", "arm64"])
        self.assertEqual(pr("desktop/app/src/win/tray.rs")["linux_arch"], ["x64"])

    def test_linux_packaging(self):
        result = pr("desktop/packaging/linux/build-rpm.sh")
        self.assertEqual(ran(result), {"code", "linux_pkg", "fast_profile"})
        self.assertIn("linux_pkg", ran(pr("desktop/app/i18n/nectarlink_de.ts")))
        widget = pr("desktop/plasma/package/contents/ui/main.qml")
        self.assertEqual(ran(widget), {"code", "linux_pkg", "fast_profile"})

    def test_the_bundled_qt_runs_the_linux_release_build(self):
        # It packages the real app and checks every library finds what it links.
        for name in ("build-deb", "qt-bundle", "build-layer-shell-qt", "check-portable", "install"):
            path = f"desktop/packaging/linux/{name}.sh"
            result = pr(path)
            self.assertEqual(ran(result), {"code", "linux_pkg", "linux_release", "fast_profile"}, path)
            self.assertEqual(result["linux_arch"], [], path)

    def test_report_service(self):
        self.assertEqual(ran(pr("tools/report-worker/src/index.ts")), {"code", "worker", "fast_profile"})

    def test_the_lock_screen_example_runs_the_qml_tests(self):
        self.assertIn("desktop", ran(pr("docs/guide/examples/PhoneUnlock.qml")))
        self.assertNotIn("desktop", ran(pr("docs/guide/linux-phone-unlock.md")))

    def test_powertoys_example(self):
        self.assertEqual(ran(pr("docs/guide/examples/powertoys/src/main.rs")), {"code", "powertoys", "fast_profile"})
        self.assertIn("powertoys", ran(classify([], "all")))

    def test_xtask_is_core_and_desktop(self):
        # Every desktop package runs `cargo xtask notices`, which reads the
        # bill of materials of the Qt it bundles.
        for path in ("tools/xtask/src/notices.rs", "tools/xtask/src/qt_sbom.rs"):
            result = pr(path)
            self.assertTrue({"core", "desktop", "macos_release", "linux_release"} <= ran(result), path)
        self.assertNotIn("linux_release", ran(pr("tools/xtask/src/main.rs")))

    def test_the_notices_reach_the_android_app(self):
        # Its Licenses page is made by `cargo xtask notices --android`.
        for path in ("tools/xtask/src/notices.rs", "tools/xtask/src/notices/android.rs"):
            self.assertIn("android", ran(pr(path)), path)
        self.assertNotIn("android", ran(pr("tools/xtask/src/icons.rs")))

    def test_design_tokens_are_core(self):
        # nectarlink-core embeds tokens.json and its tests and xtask's read it.
        result = pr("docs/design/tokens.json")
        self.assertIn("core", ran(result))
        self.assertEqual(result["core_os"], ["ubuntu-latest", "windows-latest"])
        self.assertNotIn("core", ran(pr("docs/design/palette.png")))

    def test_desktop_logic_is_core_and_desktop(self):
        # desktop/logic is tested with the core crates and linked by the app.
        result = pr("desktop/logic/src/lib.rs")
        self.assertTrue({"core", "desktop"} <= ran(result))
        self.assertNotIn("android", ran(result))
        self.assertEqual(result["core_os"], ["ubuntu-latest", "windows-latest"])
        for crate in ("bt", "radio"):
            self.assertTrue({"core", "desktop"} <= ran(pr(f"desktop/iphone-{crate}/src/lib.rs")))

    def test_the_home_layout_cases_reach_both_apps(self):
        # The logic crate's Home layout tests and HomeLayoutSharedCasesTest read them.
        result = pr("docs/design/home-layout-cases.json")
        self.assertTrue({"core", "android"} <= ran(result))
        self.assertEqual(result["core_os"], ["ubuntu-latest", "windows-latest"])

    def test_the_linux_tray_icon_is_desktop_code(self):
        # linux/tray.rs embeds it with include_str!.
        result = pr("desktop/packaging/linux/nectarlink-symbolic.svg")
        self.assertTrue({"desktop", "linux_pkg", "linux_release"} <= ran(result))
        self.assertEqual(result["linux_arch"], ["x64", "arm64"])

    def test_offered_languages_run_the_linux_packages(self):
        # build-translations.sh reads LANGUAGES from i18n.rs and rejects unfinished catalogues.
        result = pr("desktop/app/src/i18n.rs")
        self.assertTrue({"desktop", "linux_pkg"} <= ran(result))

    def test_brand_assets_run_the_macos_release_build(self):
        self.assertIn("macos_release", ran(pr("assets/brand/icon-512.png")))

    def test_the_changelog_runs_the_core_tests(self):
        # whats_new.rs embeds CHANGELOG.md and its Chinese, and tests them.
        for paths in (["CHANGELOG.md"], ["docs/CHANGELOG.zh-CN.md"], ["CHANGELOG.md", "android/app/build.gradle.kts"]):
            self.assertTrue({"core", "android", "desktop"} <= ran(pr(*paths)))
        self.assertEqual(classify(["CHANGELOG.md"], "push"), classify([], "all"))

    def test_checks_only(self):
        for path in ("docs/design/README-colors.txt", ".github/dependabot.yml", "deny.toml", "rustfmt.toml"):
            result = pr(path)
            self.assertEqual(ran(result), {"code", "fast_profile"}, path)
            self.assertEqual(result["core_os"], ["ubuntu-latest"], path)

    def test_build_settings_build_everything(self):
        for path in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml", "third_party/x/lib.rs",
                     ".github/workflows/ci.yml", ".github/actions/install-qt/action.yml", ".github/scripts/ci_surfaces.py"):
            result = pr(path)
            self.assertEqual(len(result["core_os"]), 4, path)
            self.assertIn("macos_release", ran(result), path)
            self.assertIn("fast_profile", ran(result), path)

    def test_unknown_paths_build_everything(self):
        for path in ("proto/schema.capnp", "tools/new-tool/main.rs", "desktop/packaging/windows/x.nsi"):
            self.assertEqual(len(pr(path)["core_os"]), 4, path)

    def test_docs_in_a_code_change_are_ignored(self):
        self.assertEqual(ran(pr("README.md", "android/build.gradle.kts")), {"code", "android", "play", "fast_profile"})


class PlatformCode(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)

    def write(self, path, text):
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text, encoding="utf-8")
        return path

    def test_apple_code_in_core_runs_core_on_macos(self):
        path = self.write("core/nectarlink-core/src/identity.rs", '#[cfg(target_os = "macos")]\nfn a() {}\n')
        self.assertIn("macos-latest", pr(path, root=self.root)["core_os"])

    def test_code_for_neither_windows_nor_linux_runs_core_on_macos(self):
        path = self.write("core/nectarlink-cli/src/main.rs", '#[cfg(not(any(windows, target_os = "linux")))]\nfn a() {}\n')
        self.assertIn("macos-latest", pr(path, root=self.root)["core_os"])

    def test_arm64_code_in_core_runs_core_on_arm64(self):
        path = self.write("core/nectarlink-core/src/simd.rs", '#[cfg(target_arch = "aarch64")]\nfn a() {}\n')
        self.assertIn("ubuntu-24.04-arm", pr(path, root=self.root)["core_os"])

    def test_portable_core_code_stays_on_linux_and_windows(self):
        path = self.write("core/nectarlink-core/src/files.rs", "fn a() {}\n")
        self.assertEqual(pr(path, root=self.root)["core_os"], ["ubuntu-latest", "windows-latest"])

    def test_a_deleted_file_counts_as_portable(self):
        self.assertEqual(pr("core/nectarlink-core/src/gone.rs", root=self.root)["core_os"], ["ubuntu-latest", "windows-latest"])


class Outputs(unittest.TestCase):
    def lines(self, result):
        return dict(line.split("=", 1) for line in outputs(result))

    def test_required_checks_that_dont_run_get_a_stand_in(self):
        out = self.lines(pr("android/app/build.gradle.kts"))
        self.assertEqual(out["core_os"], '["ubuntu-latest"]')
        self.assertEqual(out["core_stub_os"], '["windows-latest"]')
        self.assertEqual(out["linux_arch"], "[]")
        self.assertEqual(out["linux_stub_arch"], '["x64"]')
        self.assertEqual(out["android"], "true")
        self.assertEqual(out["desktop"], "false")

    def test_docs_only_stands_in_for_every_required_check(self):
        out = self.lines(classify(["README.md"], "pull-request"))
        self.assertEqual(out["core_stub_os"], '["ubuntu-latest","windows-latest"]')
        self.assertEqual(out["linux_stub_arch"], '["x64"]')

    def test_everything_needs_no_stand_ins(self):
        out = self.lines(classify([], "all"))
        self.assertEqual(out["core_stub_os"], "[]")
        self.assertEqual(out["linux_stub_arch"], "[]")


@unittest.skipUnless(shutil.which("bash"), "needs bash")
class AgreesWithDocsOnly(unittest.TestCase):
    PATHS = [
        "README.md", "docs/guide/a.md", "docs/design/tokens.json", "docs/adr/0001.md", "docs/img/a.png",
        "LICENSES/MIT.txt", "LICENSE", ".github/ISSUE_TEMPLATE/bug_report.yml", ".github/dependabot.yml",
        "desktop/app/README.md", "core/nectarlink-core/src/lib.rs", "CHANGELOG.md",
    ]

    def test_each_path(self):
        script = HERE / "docs-only.sh"
        for path in self.PATHS:
            # Bytes, so Windows doesn't turn the newline into CRLF.
            docs = subprocess.run(["bash", str(script)], input=f"{path}\n".encode()).returncode == 0
            self.assertEqual(is_docs(path), docs, path)


if __name__ == "__main__":
    unittest.main()
