// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The Photos viewer's stage: the photo or video, zoom and the side arrows.
Item {
    id: stage
    required property Item page
    required property Item viewerBar
}
