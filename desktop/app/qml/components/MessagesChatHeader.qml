// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The header of the open Messages conversation, or the "To" row of a new text.
Item {
    id: chatHeader
    required property Item page
    required property Selection msgSel
    required property Item composer
}
