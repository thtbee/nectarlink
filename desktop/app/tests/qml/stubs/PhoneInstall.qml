// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhoneInstall in QML tests.
QtObject {
    function dismiss() {}
    function getTools() {}
    function install(serial) {}
    function openOnPhone(serial) {}
    function replace(serial) {}
    property string state: "{}"
    function watch(on) {}
}
