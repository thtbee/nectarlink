// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Opens a file or folder picker (QtQuick.Dialogs) and makes sure a click on
// Send files never just does nothing (#1328). Qt's own `open()` returns
// without a word while it thinks a picker is still open, and when no picker
// could be made; Windows' picker can also close at once without showing.
//
// - A picker Qt still counts as open when the person asks again isn't on
//   screen: it's closed, and Qt's own picker (`fallback`) opens instead.
// - One that closes within `instantMs` of opening never showed: the fallback
//   opens, when there is one.
// - Every open, and what happened, goes to the app's log
//   (AppController.filePickerShown), which also says so when none opened.
QtObject {
    id: opener

    // Shorter than anyone could find the Cancel button.
    property int instantMs: 400

    // The pickers whose `rejected` is watched, and when each last opened.
    property var _watched: []
    property var _openedAt: ({})

    // Opens `dialog` for `what` (a short name for the log, such as
    // "send_files"); `fallback` is the same picker drawn by Qt, or null.
    // Returns how it went: "opened", "fallback", "reopened" or "failed".
    function open(dialog, what, fallback) {
        let picker = dialog
        let outcome = "opened"
        // Closed on purpose below: not a picker that closed by itself.
        _openedAt[what] = 0
        if (dialog.visible) {
            dialog.close()
            if (fallback && fallback !== dialog) {
                picker = fallback
                outcome = "fallback"
            } else {
                outcome = "reopened"
            }
        }
        if (picker !== dialog && picker.visible)
            picker.close()
        return _show(picker, what, fallback, outcome)
    }

    function _show(picker, what, fallback, outcome) {
        _watch(picker, what, fallback)
        const opened = Date.now()
        _openedAt[what] = opened
        picker.open()
        // It closed while opening and the fallback has been tried: said already.
        if (_openedAt[what] !== opened)
            return "fallback"
        const result = picker.visible ? outcome : "failed"
        AppController.filePickerShown(what, result)
        return result
    }

    function _watch(picker, what, fallback) {
        if (_watched.indexOf(picker) >= 0)
            return
        _watched.push(picker)
        picker.rejected.connect(function () { opener._closed(picker, what, fallback) })
    }

    function _closed(picker, what, fallback) {
        const opened = _openedAt[what] || 0
        if (Date.now() - opened >= instantMs)
            return
        _openedAt[what] = -1
        // Closed before anyone could have seen it.
        if (fallback && picker !== fallback)
            _show(fallback, what, null, "fallback")
        else
            AppController.filePickerShown(what, "failed")
    }
}
