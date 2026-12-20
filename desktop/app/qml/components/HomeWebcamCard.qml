// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's webcam card: the phone as this PC's webcam, its picture, source and
// resolution, while it streams.
HomeCardFrame {
    id: webcamFrame
    required property Item home
    required property Item column
    required property HomeGrid grid
    required property Flickable homeFlick
}
