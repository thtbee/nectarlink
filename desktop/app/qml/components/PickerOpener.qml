// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Opens a file or folder picker (QtQuick.Dialogs) and makes sure a click on
// Send files never just does nothing (#1328). Qt's own `open()` returns
// without a word while it thinks a picker is still open, and when no picker
// could be made; Windows' picker can also close at once without showing.
//
// - A picker Qt still counts as open when the person asks again isn't on
//   screen: it's closed, and Qt's own picker (`fallback`) opens instead.
//   The closed one is never opened again (#1626): Windows' picker runs on a
//   thread of its own, which still answers after close(). Opened again at
//   once, that late answer closes the new picker while Qt is starting it,
//   and Qt's thread then runs with no picker and the app crashes. Nothing
//   tells QML when that answer has come, so it stays closed for good.
// - Asked again within `startMs` of opening, as a double-click does, it's
//   still coming up and is left alone (#1948). Qt starts Windows' picker with
//   a timer that close() doesn't stop, so closed before that timer fires, its
//   thread runs with no picker and the app crashes the same way.
// - One that closes within `instantMs` of opening never showed: the fallback
//   opens, when there is one.
// - Every open, and what happened, goes to the app's log
//   (AppController.filePickerShown), which also says so when none opened.
QtObject {
    id: opener

    // Shorter than anyone could find the Cancel button.
    property int instantMs: 400
    // How long a picker counts as coming up. A Timer, not the clock: it only
    // fires once the app handles events again, and by then Qt's own has too.
    property int startMs: 1000

    // The pickers whose `rejected` is watched, and when each last opened.
    property var _watched: []
    property var _openedAt: ({})
    // Pickers closed here while Qt still counted them open: not opened again.
    property var _retired: []
    // Pickers opened within the last `startMs`: not closed here.
    property var _starting: []
    property Timer _started: Timer {
        interval: opener.startMs
        onTriggered: opener._starting = []
    }

    // Opens `dialog` for `what` (a short name for the log, such as
    // "send_files"); `fallback` is the same picker drawn by Qt, or null.
    // Returns how it went: "opened", "fallback" or "failed".
    function open(dialog, what, fallback) {
        if (_comingUp(dialog) || (fallback && _comingUp(fallback)))
            return "opened"
        let picker = dialog
        let outcome = "opened"
        // Closed on purpose below: not a picker that closed by itself.
        _openedAt[what] = 0
        if (dialog.visible) {
            dialog.close()
            if (_retired.indexOf(dialog) < 0)
                _retired.push(dialog)
        }
        if (_retired.indexOf(dialog) >= 0) {
            if (!fallback || fallback === dialog) {
                AppController.filePickerShown(what, "failed")
                return "failed"
            }
            picker = fallback
            outcome = "fallback"
        }
        if (picker !== dialog && picker.visible)
            picker.close()
        return _show(picker, what, fallback, outcome)
    }

    function _comingUp(picker) {
        return picker.visible && _starting.indexOf(picker) >= 0
    }

    function _show(picker, what, fallback, outcome) {
        _watch(picker, what, fallback)
        const opened = Date.now()
        _openedAt[what] = opened
        if (_starting.indexOf(picker) < 0)
            _starting.push(picker)
        _started.restart()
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
