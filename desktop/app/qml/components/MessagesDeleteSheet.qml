// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Asks before Messages deletes conversations or messages: on this PC only,
// or on the phone too.
Sheet {
    id: deleteSheet
    required property Item page
}
