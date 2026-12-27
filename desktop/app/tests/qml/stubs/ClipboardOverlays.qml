// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust ClipboardOverlays in QML tests: Now playing open,
// the Shelf and the edge drop pill closed, no laser, and the default
// clipboard history limits. The Shelf records what it asks for.
QtObject {
    property bool mediaFlyoutOpen: true
    property bool mediaFlyoutHover: false
    property bool mediaFlyoutNoActivate: false
    property int mediaFlyoutRevision: 0
    property int closeFlyoutCalls: 0
    property bool lastCloseFromFocusLoss: false
    property int activateFlyoutCalls: 0
    property var lastPositionedSize: null
    signal mediaFlyoutHoverLeft()
    property int openNowPlayingCalls: 0
    function openNowPlaying() { openNowPlayingCalls++ }
    function shelfWorkArea(x, y, width, height) { return "[0,0,1920,1080]" }
    property real laserX: 0
    property real laserY: 0
    property bool laserActive: false
    property int styleShelfWindowCalls: 0
    function styleShelfWindow() { styleShelfWindowCalls++ }
    function dropShelfSurface() { recordShelfCall("dropSurface", []) }
    function noteShelfDrawn() { recordShelfCall("drawn", []) }
    function closeMediaFlyout(fromFocusLoss) {
        closeFlyoutCalls++
        lastCloseFromFocusLoss = Boolean(fromFocusLoss)
        // In the app's order: closed first, then the hover state cleared.
        mediaFlyoutOpen = false
        mediaFlyoutHover = false
        mediaFlyoutNoActivate = false
    }
    function mediaFlyoutPosition(width, height) { return ({}) }
    function positionMediaFlyout(width, height) { lastPositionedSize = { width: width, height: height } }
    function activateMediaFlyout() {
        activateFlyoutCalls++
        mediaFlyoutHover = false
        mediaFlyoutNoActivate = false
    }
    property bool edgeDropOpen: false
    property bool edgeDropHovering: false
    property bool edgeDropSent: false
    property bool edgeDropOnline: true
    property bool edgeDropOpenOnDevice: false
    property int edgeDropFileCount: 0
    property string edgeDropPhoneName: ""
    function styleEdgeDropWindow() {}
    function finishEdgeDropClose() { edgeDropOpen = false }
    function clearClipboardHistory() { recordShelfCall("clearAll", []) }
    function clearUnpinnedClipboardHistory() { recordShelfCall("clearUnpinned", []) }
    property bool shelfCopySucceeds: true
    property string shelfPasteOutcome: "pasted"
    function copyClipboardHistory(id) {
        recordShelfCall("copyClip", [id])
        return shelfCopySucceeds
    }
    function pasteClipboardHistory(id) {
        recordShelfCall("pasteClip", [id])
        return shelfPasteOutcome
    }
    function noteShelfTarget() { recordShelfCall("noteShelfTarget", []) }
    function deleteClipboardHistory(id) {}
    function pinClipboardHistory(id, pinned) {}
    function sendClipboard(device) {}
    // The Shelf (ShelfWindow.qml): what it was given and what it asked for.
    property bool shelfOpen: false
    property bool shelfNoActivate: false
    property var shelfCalls: []
    function recordShelfCall(name, args) { shelfCalls = shelfCalls.concat([{ name: name, args: args }]) }
    function closeShelf() { recordShelfCall("closeShelf", []) }
    function setShelfWatchingOutside(watching) { recordShelfCall("watchOutside", [watching]) }
    // A mouse button held down somewhere (#1324).
    property bool pointerHeld: false
    function shelfPointerHeld() { return pointerHeld }
    signal shelfPressedAway()
    function refreshShelf() {}
    // The edge hover trigger, as off Windows: no edge sample, and opening
    // from the edge does nothing but is recorded.
    function openShelfFromEdge() { recordShelfCall("openShelfFromEdge", []) }
    function shelfEdgeSample() { return "" }
    function setShelfDevice(device) { recordShelfCall("setShelfDevice", [device]) }
    function dropToShelf(device, urls, text) { recordShelfCall("dropToShelf", [device, urls, text]) }
    function startShelfDrag(kind, id, text) { recordShelfCall("startShelfDrag", [kind, id, text]); return false }
    function activateShelfItem(kind, action, idOrPath) {
        recordShelfCall("activateShelfItem", [kind, action, idOrPath])
    }
    function movePinnedClipboardHistory(id, beforeId) { recordShelfCall("movePinned", [id, beforeId]) }
    function editClipboardHistoryText(id, text) { recordShelfCall("editText", [id, text]) }
    property string clipboardHistoryPolicy: '{"incognito":false,"items":50,"seconds":604800,"until":0}'
    // As the app: new limits keep a timed incognito's end; turning it off or on from a switch drops it (#1611).
    function applyClipboardHistoryPolicy(incognito, items, seconds) {
        const was = JSON.parse(clipboardHistoryPolicy)
        const until = incognito && was.incognito ? (was.until || 0) : 0
        clipboardHistoryPolicy = JSON.stringify({ incognito: incognito, items: items, seconds: seconds, until: until })
    }
    property var incognitoStarts: []
    function startIncognito(minutes) {
        incognitoStarts = incognitoStarts.concat([minutes])
        const was = JSON.parse(clipboardHistoryPolicy)
        const until = minutes > 0 ? Math.floor(Date.now() / 1000) + minutes * 60 : 0
        clipboardHistoryPolicy = JSON.stringify({ incognito: true, items: was.items, seconds: was.seconds, until: until })
    }
    function clearClipboardHistoryRange(minutes) { recordShelfCall("clearRange", [minutes]) }
    // What clipboardHistoryPolicyRemoves answers, and the limits it was last asked about.
    property int clipsToDelete: 0
    property var clipLimitsAsked: null
    function clipboardHistoryPolicyRemoves(items, seconds) {
        clipLimitsAsked = [items, seconds]
        return clipsToDelete
    }
    function sendClipboardHistory(device, id) { recordShelfCall("sendClipboardHistory", [device, id]) }
    property string timelinePreview: "[]"
}
