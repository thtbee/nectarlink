// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Home's LocalSend card: nearby devices running LocalSend, while one is near.
HomeCardFrame {
    id: localSendFrame
    required property Item page
    required property FileDialog localsendFilePicker
}
