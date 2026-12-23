// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import app.nectarlink

// What plays on a phone or this PC: compact by default and adjustable (expand/collapse),
// with a native GPU-blurred album art backdrop, animated equalizer bars,
// smooth track transitions, a 60fps animated progress bar with traveling shimmer,
// -10s / +10s seek controls, inline volume slider, and one-tap Glass/Artwork theme sync.
Card {
    id: card
    required property string deviceId
    required property string playerId
    required property string app
    required property string title
    required property string artist
    required property bool playing
    required property real duration
    required property real position
    required property real positionAt
    required property string art
    required property bool canPlay
    required property bool canPause
    required property bool canNext
    required property bool canPrevious
    required property bool canSeek
    // An iPhone's volume goes in steps, and it doesn't say how loud it is.
    required property bool volumeSteps

    property bool embeddedInHero: false
    property bool hasMultipleSources: false
    // This PC's players, `[{ id, app, playing }]`: two or more get a picker (#665).
    property var pcPlayers: []
    property string activeSource: deviceId === "local" ? "local" : "phone"
    property int phoneVolume: 65
    signal sourceSelected(string source)
    signal playerSelected(string playerId)
    signal sourceAppOpened()

    // Every player the card's selection can show (#869), as
    // NowPlayingSelection.allPlayers lists them. With two or more, the card
    // offers a list of the others under it, remembered in Preferences.mediaView.
    property var allPlayers: []
    property int listMaxRows: 4
    signal listPlayerPicked(string device, string playerId)
    // Custom order (#910): this PC's player buttons can be dragged, or moved
    // with Ctrl and an arrow key; the parent saves the new place.
    signal playerMoved(string playerId, int toIndex)
    readonly property bool arrangePlayers: Preferences.mediaPlayerOrder === "custom"
    property bool chipDragging: false
    // The button to focus again once a keyboard move has rebuilt the row.
    property string chipFocusAfterMove: ""
    readonly property bool canList: allPlayers.length > 1
    readonly property bool listView: canList && Preferences.mediaView === "list"
    readonly property bool activeAtBottom: listView && Preferences.mediaActiveAtBottom
    // The Phone/PC switch, swipes and pager dots; the list replaces them.
    readonly property bool sourceSwitch: hasMultipleSources && !listView
    // The others, the playing ones first and otherwise in the selection's order.
    // Reversed when the active player sits at the bottom (#1109) so the next
    // playing track stays closest to it.
    readonly property var otherPlayers: {
        const others = allPlayers.filter(p => !(p.device === card.deviceId && p.id === card.playerId))
        const ordered = others.filter(p => p.playing).concat(others.filter(p => !p.playing))
        return card.activeAtBottom ? ordered.slice().reverse() : ordered
    }
    // The list's rows, updated in place while the same players show, so a
    // track change or a new position doesn't rebuild them or reload artwork.
    ListModel { id: otherModel }
    function syncOtherModel() {
        const want = card.listView ? card.otherPlayers : []
        const rowOf = (p) => ({
            device: String(p.device), playerId: String(p.id), app: String(p.app || ""),
            title: String(p.title || ""), deviceName: String(p.deviceName || ""), art: String(p.art || ""),
            playing: Boolean(p.playing), canPlay: Boolean(p.canPlay), canPause: Boolean(p.canPause)
        })
        let same = otherModel.count === want.length
        for (let i = 0; same && i < want.length; i++) {
            const row = otherModel.get(i)
            same = row.device === String(want[i].device) && row.playerId === String(want[i].id)
        }
        if (!same) {
            otherModel.clear()
            want.forEach(p => otherModel.append(rowOf(p)))
            return
        }
        want.forEach((p, i) => {
            const next = rowOf(p)
            const row = otherModel.get(i)
            for (const key in next) {
                if (row[key] !== next[key])
                    otherModel.setProperty(i, key, next[key])
            }
        })
    }
    onOtherPlayersChanged: syncOtherModel()
    onListViewChanged: syncOtherModel()
    Component.onCompleted: syncOtherModel()

    // Plain Now playing (#909): the app's colours, no artwork glow behind the card.
    readonly property bool plain: Preferences.mediaSolidColour

    // Default layout (#1106): compact, extra controls without volume, or full.
    // `expanded` is what the card opens to: the layout, or the parent's own
    // binding (Home opens the player on a large card). The header chevron
    // flips what shows until that or the layout changes again, and never
    // writes `expanded`, so the parent's binding keeps working.
    property bool expanded: Preferences.mediaLayout === "full"
    // The chevron's choice, or null to follow `expanded`.
    property var expandedChoice: null
    readonly property bool expandedShown: expandedChoice !== null ? expandedChoice : expanded
    function toggleExpanded() {
        expandedChoice = !expandedShown
    }
    onExpandedChanged: expandedChoice = null
    Connections {
        target: Preferences
        function onMediaLayoutChanged() {
            card.expandedChoice = null
        }
    }
    readonly property bool controlsOnly: !expandedShown && Preferences.mediaLayout === "controls"
    readonly property bool showExpandedControls: expandedShown || controlsOnly
    readonly property bool showVolumeBar: expandedShown
    // Floating surfaces (such as the tray flyout) keep rendering even when unactivated.
    property bool alwaysActive: false
    // Bare (#1172): the player is the whole content of its own Now playing
    // card, so it lines up with the card's title instead of insetting again.
    padding: bare ? 0 : (showExpandedControls ? 14 : 12)
    radius: embeddedInHero ? 22 : Theme.radiusLg

    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    readonly property bool activelyRendered: card.visible && card.windowShown
        && (alwaysActive || Qt.application.state === Qt.ApplicationActive)
    readonly property bool windowResizing: Window.window && Window.window.resizing ? true : false

    readonly property string trackSummary: {
        const track = card.title.length > 0 ? card.title : (card.app.length > 0 ? card.app : qsTr("Now playing"))
        const by = card.artist.length > 0 ? card.artist : (card.title.length > 0 ? card.app : "")
        const state = card.playing ? qsTr("Playing") : qsTr("Paused")
        return by.length > 0 ? (track + ", " + by + ", " + state) : (track + ", " + state)
    }

    Accessible.role: Accessible.Grouping
    Accessible.name: trackSummary

    // Inside the phone card it's a glass panel on the hero colours; on its own
    // card (bare) it takes that card's surface and paints nothing behind itself.
    color: bare
        ? "transparent"
        : embeddedInHero
        ? Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, Theme.glass ? (Theme.dark ? 0.46 : 0.56) : (Theme.dark ? 0.52 : 0.68))
        : Theme.cardColor
    border.width: bare ? 0 : embeddedInHero ? (Theme.glass ? 1 : 0) : (Theme.graphite || Theme.ambientBlurActive ? 1 : 0)
    border.color: embeddedInHero
        ? Qt.rgba(1, 1, 1, Theme.dark ? 0.10 : 0.34)
        : Theme.cardBorder

    implicitHeight: contentCol.implicitHeight + padding * 2
    height: implicitHeight

    // Rounded-masked internal blurred album-art glow inside the media player card (zero rectangular corner bleed!)
    Item {
        id: cardArtBackdrop
        x: -card.padding
        y: -card.padding
        width: card.width
        height: card.height
        z: 0
        objectName: "cardArtBackdrop"
        // Not on a bare player: the glow would draw a second, tinted card
        // inside the one it sits on.
        visible: card.art.length > 0 && cardArtBg.status === Image.Ready && !Theme.graphite && !card.plain && !card.bare
        opacity: Theme.dark ? 0.38 : 0.26
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 320 } }

        // The layers follow the artwork's status, which goes back to Loading
        // when the artwork reloads (see LayerGate).
        LayerGate {
            id: cardArtGate
            wanted: card.activelyRendered && cardArtBackdrop.visible
        }

        Rectangle {
            id: cardArtMask
            anchors.fill: parent
            radius: card.radius
            visible: false
            layer.enabled: cardArtGate.on
            layer.textureSize: Qt.size(192, 96)
            layer.smooth: true
        }

        Image {
            id: cardArtBg
            anchors.fill: parent
            source: card.art
            sourceSize: Qt.size(96, 96)
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: false
            layer.enabled: cardArtGate.on
            layer.textureSize: Qt.size(96, 96)
            layer.smooth: true
        }

        MultiEffect {
            visible: card.activelyRendered && cardArtBackdrop.visible
            anchors.fill: parent
            source: cardArtBg
            autoPaddingEnabled: false
            blurEnabled: true
            blurMax: 32
            blur: 1.0
            saturation: 0.45
            maskEnabled: true
            maskSource: cardArtMask
            maskThresholdMin: 0.5
            maskSpreadAtMin: 1.0
        }
    }

    // Low-overhead 2Hz timer while playing so seek bar and timestamps advance without continuous 60-120Hz GPU scene-graph redraws.
    property real now: Date.now()
    Timer {
        interval: 500
        repeat: true
        running: card.activelyRendered && card.playing && card.duration > 0
        onTriggered: card.now = Date.now()
        onRunningChanged: card.now = Date.now()
    }
    onPositionAtChanged: now = Date.now()

    // Smoothly animate title/artist when the track or active media source changes.
    onTitleChanged: {
        // Another track starts at its own place.
        seekPlace.drop()
        if (!Theme.reduceMotion && card.activelyRendered)
            trackInfo.trackSwitchAnim.restart()
    }
    onDeviceIdChanged: {
        if (!Theme.reduceMotion && card.activelyRendered)
            sourceSlideAnim.restart()
    }

    function switchSource(targetSource) {
        const currentSrc = card.isLocalPc ? "local" : "phone"
        if (!card.sourceSwitch || targetSource === currentSrc)
            return
        sourceSlideOffset.x = targetSource === "local" ? 18 : -18
        sourceSlideAnim.restart()
        card.sourceSelected(targetSource)
    }

    readonly property real elapsed: position < 0 ? 0
        : Math.min(duration > 0 ? duration : Infinity, position + (playing ? Math.max(0, now - positionAt) : 0))
    // While dragging, the bar shows where the user is pointing.
    readonly property HeldValue seekPlace: HeldValue { actual: card.elapsed; tolerance: 2000 }
    readonly property real shown: seekPlace.shown
    // Quantized to 1Hz seconds so timestamp text never re-layouts 60-120 times per second.
    readonly property int shownSeconds: Math.floor(Math.max(0, card.shown) / 1000)
    readonly property int remainingSeconds: Math.floor(Math.max(0, card.duration - card.shown) / 1000)

    readonly property bool isLocalPc: card.deviceId === "local"
    readonly property bool canOpenSourceApp: card.isLocalPc && MediaList.canOpenApp && card.playerId.length > 0
    readonly property string openAppLabel: card.app.length > 0 ? qsTr("Open %1").arg(card.app) : qsTr("Open app")
    readonly property HeldValue volume: HeldValue { actual: card.isLocalPc ? DeckController.volume : card.phoneVolume }
    readonly property int currentVolume: Math.round(volume.shown)
    function setVolume(level) {
        const next = Math.max(0, Math.min(100, level))
        volume.set(next)
        send("volume", next)
    }
    readonly property bool currentMuted: isLocalPc ? DeckController.muted : (currentVolume <= 0)

    function send(action, to) { MediaList.command(deviceId, playerId, action, to === undefined ? 0 : to) }
    function openSourceApp() {
        if (!card.canOpenSourceApp)
            return
        card.send("open_app")
        card.sourceAppOpened()
    }
    function skipBy(deltaMs) {
        if (!card.canSeek || card.duration <= 0) return
        const target = Math.round(Math.max(0, Math.min(card.duration, card.shown + deltaMs)))
        card.seekPlace.set(target)
        card.send("seek", target)
    }
    function clockFromSec(s) {
        const sec = Math.max(0, s)
        const h = Math.floor(sec / 3600)
        const m = Math.floor((sec % 3600) / 60)
        const ss = String(sec % 60).padStart(2, "0")
        return h > 0 ? h + ":" + String(m).padStart(2, "0") + ":" + ss : m + ":" + ss
    }

    // Horizontal swipe & wheel gesture handler when both Phone and PC media are available
    DragHandler {
        id: cardSwipeDrag
        enabled: card.sourceSwitch && !progressRow.seek.pressed && !expandedControls.volMouse.pressed && !card.chipDragging
        target: null
        yAxis.enabled: false
        property real startX: 0
        onActiveChanged: {
            if (active) {
                startX = centroid.position.x
            } else {
                const dx = centroid.position.x - startX
                if (dx <= -28)
                    card.switchSource(card.isLocalPc ? "phone" : "local")
                else if (dx >= 28)
                    card.switchSource(card.isLocalPc ? "phone" : "local")
            }
        }
    }

    function wheelSource(dx) {
        if (dx <= -30)
            card.switchSource("local")
        else if (dx >= 30)
            card.switchSource("phone")
    }

    // A sideways wheel, or Shift with the wheel, switches the source. A plain
    // turn isn't taken (a WheelHandler stops every event it wants), so the
    // page under the card keeps scrolling.
    WheelHandler {
        enabled: card.sourceSwitch
        orientation: Qt.Horizontal
        acceptedDevices: PointerDevice.TouchPad | PointerDevice.Mouse
        onWheel: (event) => card.wheelSource(event.angleDelta.x)
    }
    WheelHandler {
        enabled: card.sourceSwitch
        acceptedDevices: PointerDevice.TouchPad | PointerDevice.Mouse
        acceptedModifiers: Qt.ShiftModifier
        onWheel: (event) => card.wheelSource(event.angleDelta.y)
    }

    Item {
        id: contentCol
        readonly property real spacing: card.showExpandedControls ? 10 : 7
        width: parent.width
        implicitHeight: activeSection.implicitHeight + (otherSection.visible ? (otherSection.implicitHeight + spacing) : 0)
        height: implicitHeight
        z: 2
        transform: Translate { id: sourceSlideOffset; x: 0 }

        ParallelAnimation {
            id: sourceSlideAnim
            NumberAnimation {
                target: contentCol
                property: "opacity"
                from: 0.35
                to: 1.0
                duration: 190
                easing.type: Easing.OutCubic
            }
            NumberAnimation {
                target: sourceSlideOffset
                property: "x"
                to: 0
                duration: 210
                easing.type: Easing.OutCubic
            }
        }

        Column {
            id: activeSection
            objectName: "activePlayerSection"
            width: parent.width
            y: card.activeAtBottom && otherSection.visible ? (otherSection.implicitHeight + contentCol.spacing) : 0
            spacing: contentCol.spacing

        // ---- Compact header row: equalizer indicator + segmented Phone/PC switcher + app label + actions ----
        NowPlayingHeader {
            id: headerBar
            card: card
        }

        // ---- This PC's players, when it has several: pick the one to control (#665) ----
        NowPlayingChips {
            card: card
        }

        // ---- Main track row (cover + metadata + inline controls when compact) ----
        NowPlayingTrack {
            id: trackInfo
            card: card
        }

        // ---- Animated Seek bar with traveling shimmer & glowing playhead ----
        // A player with no length (a movie player, a live stream) shows no bar,
        // but the row keeps its room so the buttons stay put between sources (#864).
        NowPlayingProgress {
            id: progressRow
            card: card
        }

        // ---- Expanded transport + volume + audio output controls ----
        NowPlayingExpandedControls {
            id: expandedControls
            card: card
        }

        // ---- Interactive Carousel Pager Dots when both Phone and PC have active media ----
        NowPlayingSourceDots {
            id: sourcePagerDots
            card: card
            anchors.horizontalCenter: parent.horizontalCenter
        }
        }

        // ---- Every other player, in the list view (#869, #1109) ----
        NowPlayingOtherPlayers {
            id: otherSection
            card: card
            activeSection: activeSection
            contentCol: contentCol
            otherModel: otherModel
        }
    }
}
