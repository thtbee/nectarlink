// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// Where to attach from in Messages, above the composer's attach button.
Item {
    id: attachMenu
    required property Item page
    required property Item composer
    required property FileDialog imageFileDialog
    required property PhonePickerSheet phonePicker
}
