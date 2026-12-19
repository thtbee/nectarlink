// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// A brief confirmation pill over the mirrored phone: screenshots,
// recordings, file drops.
Rectangle {
    id: noticePill
    required property Window win
    required property Item video
    required property Item hintBanner
    required property DropArea mirrorDropArea
}
