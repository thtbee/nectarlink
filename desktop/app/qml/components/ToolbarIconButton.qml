// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// An icon-only action in a row of small buttons (`Button`, size "sm"), as in
// the Photos and Files toolbars: their height and icon size, tonal, with its
// name as the tip and for screen readers, so the row lines up (#1104).
IconButton {
    readonly property int rowHeight: Theme.fluent ? 28 : 32
    implicitWidth: hasText ? textWidth : rowHeight
    implicitHeight: rowHeight
    iconSize: Theme.iconXs
    tonal: true
}
