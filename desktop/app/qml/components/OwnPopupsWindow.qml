// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// NectarLink's own pop-ups for phone notifications (Discussion #1732), in a
// corner of the main screen where the system's own aren't. The newest is
// first. A few show at a time, the others wait for their turn, and their time
// (Preferences.ownPopupSeconds) runs only while they're seen. The window never
// takes the keyboard by itself: only for a reply, or when gone to from the
// Command palette. While the pointer is on it nothing moves in or away.
Window {
    id: win
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    // Its Wayland layer is told by this name (linux_layer_shell.cpp).
    objectName: "nectarPopups"
    title: qsTr("NectarLink pop-ups")

    // Qt's own name for it: shown without being activated.
    property bool _q_showWithoutActivating: true
    // A reply is being written, or the keyboard was brought here.
    property bool takesKeys: false
    property bool hadKeys: false
    // The keyboard was brought here from the Command palette.
    property bool gone: false
    readonly property bool onWayland: Qt.platform.pluginName.startsWith("wayland")
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        | (takesKeys || onWayland ? 0 : Qt.WindowDoesNotAcceptFocus)
    color: "transparent"

    // ---- What shows ----
    property int most: 4
    property int total: 0
    property var order: []
    readonly property int waiting: Math.max(0, total - order.length)
    readonly property bool writing: {
        for (let i = 0; i < cards.count; i++) {
            const card = cards.itemAt(i)
            if (card && card.writing)
                return true
        }
        return false
    }
    readonly property bool busy: pointer.hovered || writing || (active && takesKeys)
    onBusyChanged: if (!busy) arrange()

    function arrange() {
        let all = []
        try { all = JSON.parse(OwnPopups.items || "[]") } catch (e) {}
        const byId = {}
        for (const row of all)
            byId[row.id] = row
        // A reply being written is never thrown away: its pop-up stays, though its notification
        // is gone or shows another chat, until it's closed by hand. What it said goes.
        let left = 0
        for (let i = 0; i < cards.count; i++) {
            const card = cards.itemAt(i)
            if (!card || !card.writing || byId[card.popup.id] !== undefined)
                continue
            const p = card.popup
            byId[p.id] = { id: p.id, title: p.title, source: p.source, icon: p.icon, alert: p.alert, gone: true }
            left++
        }
        // Someone is busy with these: they stay where they are, and what's new waits.
        let ids = busy ? order.filter(id => byId[id] !== undefined) : []
        if (ids.length === 0)
            ids = all.slice(0, most).map(row => row.id)
        order = ids
        total = all.length + left
        shownRows.sync(ids.map(id => byId[id]))
        settle.restart()
    }
    // By hand: a reply being written goes with it.
    function dismiss(card) {
        const id = card.popup.id, gone = card.gone
        if (card.writing)
            card.endReply()
        if (!gone)
            glides.leave(card, () => OwnPopups.dismiss(id))
    }
    // All of them, by hand too.
    function clearAll() {
        const written = []
        for (let i = 0; i < cards.count; i++) {
            const card = cards.itemAt(i)
            if (card && card.writing)
                written.push(card)
        }
        written.forEach(card => card.endReply())
        OwnPopups.clearAll()
    }
    Connections {
        target: OwnPopups
        function onItemsChanged() { win.arrange() }
        function onAskedChanged() { goThere.restart() }
    }

    property bool ready: false
    // Hidden for a moment, for the system to give the keyboard back.
    property bool givesBack: false
    // The monitor its layer was on is gone; it comes back on another.
    property bool closedByDesktop: false
    visible: ready && order.length > 0 && !OwnPopups.held && !givesBack && !closedByDesktop
    onVisibleChanged: {
        if (!visible)
            return
        workArea = AppController.workArea()
        place()
        Qt.callLater(style)
        if (!Theme.reduceMotion)
            arrive.restart()
    }
    onClosing: (close) => {
        if (AppController.isQuitting())
            return
        close.accepted = false
        closedByDesktop = true
        comeBack.restart()
    }
    Timer {
        id: comeBack
        interval: 1500
        onTriggered: win.closedByDesktop = false
    }

    // ---- The keyboard ----
    // As LayerShellQt has it: 0 none, 1 all of it, 2 with a click.
    readonly property int layerKeys: gone ? 1 : (pointer.hovered || writing ? 2 : 0)
    onLayerKeysChanged: if (ready && AppController.layerShellSupported) Qt.callLater(style)
    function style() { ClipboardOverlays.styleShelfWindow() }

    function takeKeys() {
        takesKeys = true
        requestActivate()
    }
    function handBack() {
        const had = active
        takesKeys = false
        gone = false
        hadKeys = false
        if (had && !onWayland && visible) {
            givesBack = true
            backAgain.restart()
        }
    }
    Timer {
        id: backAgain
        interval: 60
        onTriggered: win.givesBack = false
    }
    // Once the Command palette has closed.
    Timer {
        id: goThere
        interval: 200
        onTriggered: {
            if (cards.count === 0)
                return
            win.gone = true
            win.takeKeys()
            cards.itemAt(0).forceActiveFocus(Qt.TabFocusReason)
        }
    }
    onActiveChanged: {
        if (active) {
            hadKeys = true
        } else if (hadKeys) {
            hadKeys = false
            takesKeys = false
            gone = false
        }
    }

    // Under a full-screen app on Wayland it's there and nobody sees it.
    SeenFrames {
        id: sight
        window: win
        active: win.onWayland && win.visible && Preferences.ownPopupSeconds > 0
    }

    // ---- Where it is ----
    readonly property bool atTop: OwnPopups.atTop
    readonly property int sideMargin: 12
    // Clear of Nectar Island, when that's in this corner.
    readonly property int edgeMargin: 12 + (Preferences.nectarIsland && Preferences.nectarIslandPosition === "right"
        && (Preferences.nectarIslandEdge === "bottom") !== atTop
        ? Math.round(56 * Math.max(1, Preferences.nectarIslandSize / 100)) : 0)
    onEdgeMarginChanged: {
        place()
        if (ready && AppController.layerShellSupported)
            Qt.callLater(style)
    }
    // The main screen without its taskbar, in the screen's own pixels.
    property var workArea: null
    readonly property var mainScreen: Qt.application.screens.length > 0 ? Qt.application.screens[0] : null
    readonly property real dpr: mainScreen && mainScreen.devicePixelRatio > 0 ? mainScreen.devicePixelRatio : 1
    readonly property bool areaKnown: Boolean(workArea && workArea.width && workArea.height)
    readonly property real areaHeight: areaKnown ? workArea.height / dpr
        : (mainScreen && mainScreen.desktopAvailableHeight > 0 ? mainScreen.desktopAvailableHeight : 720)
    readonly property int screenKey: mainScreen
        ? mainScreen.desktopAvailableWidth * 100000 + mainScreen.desktopAvailableHeight : 0
    onScreenKeyChanged: areaSettles.restart()
    onDprChanged: areaSettles.restart()
    Timer {
        id: areaSettles
        interval: 300
        onTriggered: {
            win.workArea = AppController.workArea()
            win.place()
        }
    }
    width: 380
    height: Math.max(1, Math.min(Math.ceil(stack.height), Math.floor(areaHeight - edgeMargin - 12)))
    onHeightChanged: place()
    function place() {
        // Wayland places it by its layer.
        if (onWayland || !mainScreen)
            return
        const x0 = areaKnown ? workArea.x / dpr : mainScreen.virtualX
        const y0 = areaKnown ? workArea.y / dpr : mainScreen.virtualY
        const w = areaKnown ? workArea.width / dpr : mainScreen.desktopAvailableWidth
        x = Math.round(x0 + w - width - sideMargin)
        y = Math.round(atTop ? y0 + edgeMargin : y0 + areaHeight - height - edgeMargin)
    }

    Component.onCompleted: {
        arrange()
        workArea = AppController.workArea()
        place()
        // Before it shows, for its layer.
        style()
        ready = true
    }

    // With "Match the screen's refresh rate" off, QML's clock stands still
    // while no window draws (IslandWindow.qml has the same).
    Timer { id: settle; interval: 600 }
    Timer {
        interval: 16
        repeat: true
        running: win.visible && settle.running && !Preferences.smoothMotion && !Theme.reduceMotion
        onTriggered: win.update()
    }

    ParallelAnimation {
        id: arrive
        NumberAnimation { target: scroller; property: "opacity"; from: 0; to: 1; duration: Theme.fadeNormal }
        NumberAnimation {
            target: slide; property: "y"; from: win.atTop ? -Theme.rowTravel : Theme.rowTravel; to: 0
            duration: Theme.moveLarge; easing.type: Easing.OutCubic
        }
    }

    Flickable {
        id: scroller
        anchors.fill: parent
        contentHeight: stack.height
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        clip: interactive
        transform: Translate { id: slide }
        Accessible.role: Accessible.List
        Accessible.name: win.title
        Keys.onEscapePressed: (event) => {
            event.accepted = true
            win.handBack()
        }

        HoverHandler { id: pointer }

        Column {
            id: stack
            width: scroller.width
            spacing: 8
            Glides { id: glides }

            Repeater {
                id: cards
                model: SyncModel { id: shownRows }
                delegate: OwnPopupCard {
                    id: card
                    required property string json
                    objectName: "ownPopup:" + popup.id
                    popup: JSON.parse(json)
                    width: stack.width
                    counting: win.visible && !win.busy && (!win.onWayland || sight.seen)
                    onKeysWanted: win.takeKeys()
                    onKeysDone: {
                        // Only its reply kept it here.
                        if (card.gone)
                            Qt.callLater(win.arrange)
                        win.handBack()
                    }
                    onDismissed: win.dismiss(card)
                    onTimeUp: {
                        const id = popup.id
                        glides.leave(card, () => OwnPopups.timeUp(id))
                    }
                }
            }

            Rectangle {
                objectName: "popupsFooter"
                visible: win.total > 1
                anchors.right: parent.right
                width: footer.width + 16
                height: 40
                radius: Theme.graphite ? Theme.radiusMd : height / 2
                color: Theme.surface
                border.width: 1
                border.color: Theme.outlineVariant
                Row {
                    id: footer
                    anchors.centerIn: parent
                    spacing: 4
                    Txt {
                        objectName: "popupsWaiting"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: win.waiting > 0
                        leftPadding: 8
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("NotificationItem", "+%n more", "", win.waiting)
                    }
                    Button {
                        objectName: "popupsClearAll"
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("NotificationsPage", "Clear all")
                        onClicked: win.clearAll()
                    }
                }
            }
        }
    }
}
