// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// A page for tst_pagehost.qml: shaped like the app's pages (an `active`
// flag that hides it), and counting what happens to it.
Item {
    id: page
    property bool active: true
    // Whether it was active when it finished building.
    property bool builtActive: false
    property int activations: 0
    property int deactivations: 0
    visible: active
    onActiveChanged: active ? activations++ : deactivations++
    Component.onCompleted: builtActive = active
}
