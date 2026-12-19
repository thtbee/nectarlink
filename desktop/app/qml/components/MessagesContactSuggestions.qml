// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Contact suggestions under the Messages "To" row, while a name or number is typed.
Rectangle {
    id: contactSuggestions
    required property Item page
    required property Item chatHeader
}
