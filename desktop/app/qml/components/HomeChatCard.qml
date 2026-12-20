// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's chat card: the latest notes or files with this device, and the way in.
HomeCardFrame {
    id: chatHomeCard
    required property Item home
    required property Item page
}
