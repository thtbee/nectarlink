// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQml.Models
import app.nectarlink

// The laser pointer's window, there while the phone holds the laser button.
// Not a Loader: Qt keeps a window that one loads hidden until the Loader itself
// is in a window, and App's never is, so the dot didn't show.
//
// Plain Wayland lets no app place a window at a screen position, so without
// wlr-layer-shell the dot would open wherever the compositor puts it
// (tiled, on Hyprland) and never follow the phone. Enable it when
// layer-shell is active; otherwise it stays off on Wayland, while the X11
// backend (QT_QPA_PLATFORM=xcb) shows it (docs/guide/known-limitations.md).
Instantiator {
    active: ClipboardOverlays.laserActive
        && (!Qt.platform.pluginName.startsWith("wayland") || AppController.layerShellSupported)
    delegate: LaserOverlay {}
}
