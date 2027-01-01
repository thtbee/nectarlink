# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import importlib.util
import json
import plistlib
import re
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("store", Path(__file__).with_name("check-ios-store-build.py"))
store = importlib.util.module_from_spec(spec)
spec.loader.exec_module(store)

FILES = "NSPrivacyAccessedAPICategoryFileTimestamp"


def write(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content if isinstance(content, bytes) else plistlib.dumps(content, fmt=plistlib.FMT_BINARY))


class StoreBuild(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.app = Path(folder.name) / "NectarLink.app"
        self.symbols = {"_stat", "_malloc"}
        self.libraries = ["/usr/lib/libSystem.B.dylib", "/System/Library/Frameworks/UIKit.framework/UIKit"]
        self.bundles = {name: self.app if name.endswith(".app") else self.app / "PlugIns" / name for name in store.IDENTIFIERS}
        for name, bundle in self.bundles.items():
            self.info(name)
            write(bundle / bundle.stem, b"\xcf\xfa\xed\xfe a program")
            write(bundle / "PrivacyInfo.xcprivacy", {
                "NSPrivacyTracking": False,
                "NSPrivacyAccessedAPITypes": [
                    {"NSPrivacyAccessedAPIType": FILES, "NSPrivacyAccessedAPITypeReasons": ["C617.1"]}
                ],
            })
        self.info("NectarLink.app", NSCameraUsageDescription="Scans the code.")
        for language in store.LANGUAGES:
            write(self.app / f"{language}.lproj" / "InfoPlist.strings", {"NSCameraUsageDescription": f"camera {language}"})
        write(self.app / "ThirdPartyNotices.txt", b"notices")
        write(self.app / "Assets.car", b"BOMStore")
        self.names = {"AppIcon", "LaunchBackground"}

    def info(self, name, **more):
        write(self.bundles[name] / "Info.plist", {
            "CFBundleIdentifier": store.IDENTIFIERS[name],
            "CFBundleExecutable": self.bundles[name].stem,
            "CFBundleSupportedPlatforms": ["iPhoneOS"],
            "CFBundleShortVersionString": "0.1.7",
            "CFBundleVersion": "1",
            "ITSAppUsesNonExemptEncryption": True,
            "UILaunchScreen": {"UIColorName": "LaunchBackground"},
            **more,
        })

    def problems(self):
        return store.check(self.app, lambda _: self.symbols, lambda _: self.libraries, lambda _: self.names)

    def assertProblem(self, *words):
        problems = self.problems()
        self.assertTrue(any(all(w in p for w in words) for p in problems), f"{words} not in {problems}")

    def test_a_good_build_passes(self):
        self.assertEqual(self.problems(), [])

    def test_the_languages_are_the_ones_the_app_says_it_has(self):
        ios = Path(__file__).resolve().parents[1]
        project = (ios / "project.yml").read_text(encoding="utf-8")
        said = re.search(r"CFBundleLocalizations:\s*\[([^\]]*)\]", project)[1]
        self.assertEqual(store.LANGUAGES, {language.strip() for language in said.split(",")})
        texts = json.loads((ios / "Resources" / "InfoPlist.xcstrings").read_text(encoding="utf-8"))["strings"]
        for key, entry in texts.items():
            self.assertEqual(store.LANGUAGES, set(entry["localizations"]), key)
        # What iOS shows when it asks: each is in the catalog, with the same English.
        asked = dict(re.findall(r"^\s+(NS\w+UsageDescription): (.+)$", project, re.M))
        self.assertEqual(asked, {key: entry["localizations"]["en"]["stringUnit"]["value"]
                                 for key, entry in texts.items() if key.endswith("UsageDescription")})

    def test_the_color_the_app_opens_on(self):
        self.names = {"AppIcon"}
        self.assertProblem("NectarLink.app", "'LaunchBackground'")
        self.names = {"LaunchBackground"}
        (self.app / "Assets.car").unlink()
        self.assertProblem("NectarLink.app", "'LaunchBackground'")
        self.info("NectarLink.app", UILaunchScreen={})
        self.assertProblem("NectarLink.app", "no color to open on")

    def test_a_background_mode_nothing_needs(self):
        self.info("NectarLink.app", UIBackgroundModes=["audio", "location"])
        self.assertProblem("NectarLink.app", "'location'")
        self.assertEqual(len(self.problems()), 1)

    def test_a_reason_missing_in_one_language(self):
        write(self.app / "tr.lproj" / "InfoPlist.strings", {"NSCameraUsageDescription": " "})
        self.assertProblem("NSCameraUsageDescription", "tr")

    def test_reasons_in_one_file_for_all_languages(self):
        for path in self.app.glob("*.lproj/InfoPlist.strings"):
            path.unlink()
        self.assertProblem("NSCameraUsageDescription", "zh-Hant")
        table = {language.replace("-", "_"): {"NSCameraUsageDescription": "x"} for language in store.LANGUAGES}
        write(self.app / "InfoPlist.loctable", {"LocProvenance": {}, **table})
        self.assertEqual(self.problems(), [])

    def test_another_phone_system_in_a_text(self):
        write(self.app / "de.lproj" / "Localizable.strings", {"a.key": "Wie auf deinem Android-Handy"})
        self.assertProblem("de.lproj", "Android")

    def test_a_plural_text_is_read_too_and_keys_are_not(self):
        write(self.app / "en.lproj" / "Localizable.strings", {"android.key": "Fine"})
        self.assertEqual(self.problems(), [])
        write(self.app / "en.lproj" / "Localizable.stringsdict", {"files": {"n": {"other": "%d APK files"}}})
        self.assertProblem("stringsdict", "APK")

    def test_addresses_test_hooks_and_private_calls_in_the_program(self):
        for text in (
            b"https://github.com/thtbee/nectarlink/releases/latest", b"https://github.com/offhive/nectarlink/releases/latest",
            b"https://raw.githubusercontent.com/offhive/nectarlink/channels/stable.sig.json", b"-nl-ui-test", b"sendmsg_x",
        ):
            write(self.app / "NectarLink", b"code " + text + b" code")
            self.assertProblem("NectarLink.app", "the program has")

    def test_the_address_of_the_source_is_fine(self):
        for project in (b"thtbee/nectarlink", b"offhive/nectarlink"):
            write(self.app / "NectarLink", b"https://github.com/" + project + b"\0")
            self.assertEqual(self.problems(), [], project)

    def test_a_private_framework(self):
        self.libraries = ["/System/Library/PrivateFrameworks/BackBoardServices.framework/BackBoardServices"]
        self.assertProblem("private", "BackBoardServices")

    def test_a_call_without_its_reason(self):
        self.symbols = {"_statfs"}
        self.assertProblem("NectarLinkShare.appex", "_statfs", "DiskSpace")

    def test_a_missing_privacy_manifest(self):
        (self.bundles["NectarLinkWidgets.appex"] / "PrivacyInfo.xcprivacy").unlink()
        self.assertProblem("NectarLinkWidgets.appex", "PrivacyInfo")

    def test_parts_that_dont_belong_together(self):
        self.info("NectarLinkShare.appex", CFBundleVersion="2")
        self.assertProblem("different versions")

    def test_a_simulator_build(self):
        self.info("NectarLink.app", CFBundleSupportedPlatforms=["iPhoneSimulator"])
        self.assertProblem("iPhoneSimulator")

    def test_a_missing_extension_and_program(self):
        (self.app / "NectarLink").unlink()
        self.assertProblem("NectarLink.app: no program")
        share = self.bundles["NectarLinkShare.appex"]
        share.rename(share.with_name("Other.appex"))
        self.assertProblem("NectarLinkShare.appex isn't in the app")
        self.assertProblem("Other.appex")


if __name__ == "__main__":
    unittest.main()
