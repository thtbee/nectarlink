// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// One-page Settings (#813): sections open independently, Fold all folds
// every one, and folding reports which, so their New settings count as seen.
Item {
    id: root

    SettingsFolds {
        id: folds
    }

    SignalSpy {
        id: foldedSpy
        target: folds
        signalName: "folded"
    }

    TestCase {
        name: "SettingsFolds"

        function init() {
            folds.open = []
            foldedSpy.clear()
        }

        function test_opening_one_never_folds_another() {
            folds.ensureOpen("calls")
            folds.ensureOpen("files")
            verify(folds.isOpen("calls"))
            verify(folds.isOpen("files"))
            compare(folds.open, ["calls", "files"])
        }

        function test_opening_an_open_section_changes_nothing() {
            folds.ensureOpen("calls")
            folds.ensureOpen("calls")
            folds.ensureOpen("")
            compare(folds.open, ["calls"])
        }

        function test_toggle_opens_and_folds() {
            folds.toggle("screen")
            verify(folds.isOpen("screen"))
            folds.toggle("screen")
            verify(!folds.isOpen("screen"))
            compare(foldedSpy.count, 1)
            compare(foldedSpy.signalArguments[0][0], ["screen"])
        }

        function test_folding_a_folded_section_says_nothing() {
            folds.fold("help")
            compare(foldedSpy.count, 0)
        }

        function test_fold_all_folds_every_open_section() {
            folds.ensureOpen("devices")
            folds.ensureOpen("appearance")
            folds.foldAll()
            compare(folds.open, [])
            compare(foldedSpy.count, 1)
            compare(foldedSpy.signalArguments[0][0], ["devices", "appearance"])
            folds.foldAll()
            compare(foldedSpy.count, 1)
        }
    }
}
