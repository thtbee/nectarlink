// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A message in an open Messages conversation (MessagesPage's Bubble):
// right-aligned when sent from the phone.
Item {
    required property Item page
    required property Selection msgSel
    required property Sheet msgImagePreviewSheet
}
