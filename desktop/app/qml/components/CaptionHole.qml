// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Keeps `target` out of the window's drag band while it's shown. A NativeWindow
// moves the window on a press in its top `captionHeight` px, so a menu or sheet
// card that reaches up there would lose its top rows to dragging. The window
// only counts a hole while the item is visible, so it's registered once.
// Windows without the band (a plain Window) are left alone.
QtObject {
    id: hole
    objectName: "captionHole"
    property Item target
    property var window: target ? target.Window.window : null

    property var _registered: null
    property Item _registeredTarget: null

    function _sync() {
        if (_registered === window && _registeredTarget === target)
            return
        _release()
        if (window && target && typeof window.addCaptionHole === "function") {
            window.addCaptionHole(target)
            _registered = window
            _registeredTarget = target
        }
    }
    function _release() {
        if (_registered && _registeredTarget)
            _registered.removeCaptionHole(_registeredTarget)
        _registered = null
        _registeredTarget = null
    }

    onWindowChanged: _sync()
    onTargetChanged: _sync()
    Component.onCompleted: _sync()
    Component.onDestruction: _release()
}
