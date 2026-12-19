// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// The mirror toolbar's menu: More (the buttons the compact toolbar leaves
// out), the layouts, and key mapping's choices.
Item {
    id: toolbarMenu
    required property Window win
    required property Item video
    required property Timer toolbarWakeTimer
    required property FileDialog keymapImport
    required property FileDialog keymapExport
    required property Item saveShotBtn
    required property Item dragOutBtn
    required property Item darkBtn
    required property Item flexibleBtn
    required property Item stayAwakeBtn
    required property Item screenOffBtn
    required property Item rotateBtn
    required property Item lockBtn
    required property Item pinBtn
    required property Item hideToolbarBtn
}
