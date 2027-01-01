# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Tests for how android_emulator.py reads what adb and the command line print."""

import unittest

import android_emulator as emulator


class Screen(unittest.TestCase):
    def test_texts_and_descriptions_with_their_middle(self):
        xml = (
            "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation=\"0\">"
            '<node text="" content-desc="" bounds="[0,0][1080,2340]">'
            '<node text="Pair" content-desc="" bounds="[100,200][300,260]" />'
            '<node text="" content-desc="1 2 3 4 5 6" bounds="[0,10][20,30]" /></node></hierarchy>'
        )
        self.assertEqual(emulator.nodes(xml), [("Pair", 200, 230), ("1 2 3 4 5 6", 10, 20)])

    def test_no_dump_is_an_empty_screen(self):
        self.assertEqual(emulator.nodes(""), [])
        self.assertEqual(emulator.nodes("ERROR: could not get idle state."), [])
        self.assertEqual(emulator.nodes("<?xml version='1.0'?><hierarchy><node"), [])

    def test_the_code_as_one_text_or_digit_by_digit(self):
        self.assertEqual(emulator.code_on(["Check the code", "0 1 2 3 4 5"]), "012345")
        self.assertEqual(emulator.code_on(["Check the code", *"012345"]), "012345")
        self.assertIsNone(emulator.code_on(["Check the code", *"0123"]))


class Link(unittest.TestCase):
    def test_the_emulators_address_joins_the_links_own(self):
        link = "nectarlink://pair?v=0&id=x&s=y&n=Test+PC&a=10.1.0.4%3A47732"
        self.assertEqual(emulator.with_host_address(link, 47732), link + "%2C10.0.2.2%3A47732")

    def test_a_link_without_addresses_gets_one(self):
        link = "nectarlink://pair?v=0&id=x&s=y&n=Test+PC"
        self.assertEqual(emulator.with_host_address(link, 1), link + "&a=10.0.2.2%3A1")


class Devices(unittest.TestCase):
    def test_a_phone_with_a_space_in_its_name(self):
        text = "sdk gphone64 x86_64      phone      online (Lan, 3 ms)  abc123\n"
        self.assertEqual(emulator.devices_in(text), [("sdk gphone64 x86_64", True, "abc123")])

    def test_one_that_is_away_and_none(self):
        self.assertEqual(emulator.devices_in("Pixel                    phone      offline  abc\n"), [("Pixel", False, "abc")])
        self.assertEqual(emulator.devices_in("No paired devices. Run `nectarlink pair` to pair one.\n"), [])


class Crashes(unittest.TestCase):
    def test_only_the_apps_own(self):
        other = "E AndroidRuntime: Process: com.android.launcher3, PID: 12"
        self.assertIsNone(emulator.crash_in(other))
        self.assertIsNone(emulator.crash_in("E AndroidRuntime: Process: app.nectarlink.test, PID: 12"))
        kotlin = "E AndroidRuntime: Process: app.nectarlink, PID: 34"
        self.assertEqual(emulator.crash_in(f"{other}\n{kotlin}"), kotlin)
        native = "F DEBUG   : pid: 5, tid: 9, name: tokio  >>> app.nectarlink <<<"
        self.assertEqual(emulator.crash_in(native), native)


class DeviceTests(unittest.TestCase):
    def test_how_each_test_ended(self):
        output = "\n".join(
            [
                "INSTRUMENTATION_STATUS: test=one",
                "INSTRUMENTATION_STATUS_CODE: 1",
                "INSTRUMENTATION_STATUS: test=one",
                "INSTRUMENTATION_STATUS_CODE: 0",
                "INSTRUMENTATION_STATUS: test=two",
                "INSTRUMENTATION_STATUS_CODE: 1",
                "INSTRUMENTATION_STATUS: test=two",
                "INSTRUMENTATION_STATUS_CODE: -4",
                "INSTRUMENTATION_STATUS: test=three",
                "INSTRUMENTATION_STATUS_CODE: 1",
            ]
        )
        self.assertEqual(emulator.results_in(output), {"one": 0, "two": -4})


if __name__ == "__main__":
    unittest.main()
