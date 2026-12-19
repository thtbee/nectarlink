// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The Messages box to write a text or an inline chat reply.
Rectangle {
    id: composer
    required property Item page
    required property Item chatHeader
    required property ListView messageList
    required property Item attachmentBar
}
