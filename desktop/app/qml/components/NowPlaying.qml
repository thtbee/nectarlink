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
    Behavior on implicitHeight {
        enabled: !Theme.reduceMotion && card.activelyRendered && !card.windowResizing
        NumberAnimation { duration: 200; easing.type: Easing.OutCubic }
    }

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
    property real dragTo: -1
    readonly property real shown: dragTo >= 0 ? dragTo : elapsed
    // Quantized to 1Hz seconds so timestamp text never re-layouts 60-120 times per second.
    readonly property int shownSeconds: Math.floor(Math.max(0, card.shown) / 1000)
    readonly property int remainingSeconds: Math.floor(Math.max(0, card.duration - card.shown) / 1000)

    readonly property bool isLocalPc: card.deviceId === "local"
    readonly property bool canOpenSourceApp: card.isLocalPc && MediaList.canOpenApp && card.playerId.length > 0
    readonly property string openAppLabel: card.app.length > 0 ? qsTr("Open %1").arg(card.app) : qsTr("Open app")
    property int dragVolume: -1
    readonly property int currentVolume: dragVolume >= 0
        ? dragVolume
        : (isLocalPc ? DeckController.volume : card.phoneVolume)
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
            objectName: "playerHeader"
            width: parent.width
            height: 24
            // The Phone / PC words show only when they fit with the app's name
            // beside them; otherwise the switch is its icons. A narrow player
            // (Now playing beside the phone, a long language) ran the words
            // over the app name and the buttons.
            readonly property real room: width - rightHeaderActions.width - 6
            readonly property real iconPill: Theme.iconXs * 2 + 24 + 2 + 6
            // With every button showing, a narrow player cut the Phone / PC
            // switch off under them (#1207): the two extras (Play on phone and
            // the artwork colours) step aside first. From fixed sizes only, so
            // it never depends on the widths it changes.
            readonly property real keptActions: 34
                + (card.canOpenSourceApp && Preferences.mediaShowOpenApp ? 34 : 0)
                + (card.canList ? 34 : 0)
            readonly property bool extrasStepAside: card.sourceSwitch
                && width - keptActions - 6 < eqBars.width + 6 + iconPill + 2 * 34
            readonly property bool sourceWords: !card.sourceSwitch
                || room >= eqBars.width + 6 + iconPill + phoneSegLabel.implicitWidth + pcSegLabel.implicitWidth + 8 + 6 + 48

            Row {
                anchors.left: parent.left
                anchors.right: rightHeaderActions.left
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                clip: true

                // 3-bar equalizer indicator (settles cleanly without continuous 60fps loop)
                Row {
                    id: eqBars
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    height: 12
                    Repeater {
                        model: 3
                        delegate: Rectangle {
                            id: eqBar
                            required property int index
                            width: 2.5
                            radius: 1.25
                            anchors.bottom: parent.bottom
                            color: card.playing ? Theme.primary : Theme.surfaceContentVariant
                            Behavior on color { ColorAnimation { duration: 200 } }
                            height: card.playing ? (eqBar.index === 1 ? 11.5 : (eqBar.index === 0 ? 7.5 : 9.5)) : 3.5
                            Behavior on height {
                                enabled: !Theme.reduceMotion
                                NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                            }
                        }
                    }
                }

                // Single source badge OR interactive dual-source segmented pill ([Phone | This PC])
                Rectangle {
                    id: sourcePill
                    objectName: "sourcePill"
                    anchors.verticalCenter: parent.verticalCenter
                    height: 24
                    width: card.sourceSwitch ? dualSourceRow.implicitWidth + 6 : singleSourceRow.implicitWidth + 12
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.08)
                    border.width: card.sourceSwitch ? 1 : 0
                    border.color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.28)

                    // Single source badge when only 1 device has media
                    Row {
                        id: singleSourceRow
                        visible: !card.sourceSwitch
                        anchors.centerIn: parent
                        spacing: 4
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: card.isLocalPc ? Icons.desktop : Icons.phone
                            color: Theme.primary
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            size: 10
                            weight: 600
                            color: Theme.surfaceContent
                            text: card.isLocalPc ? qsTr("This PC") : qsTr("Phone")
                        }
                    }

                    // Dual source segmented switcher when both Phone and PC have media
                    Row {
                        id: dualSourceRow
                        visible: card.sourceSwitch
                        anchors.centerIn: parent
                        spacing: 2

                        Rectangle {
                            id: phoneSeg
                            height: 20
                            width: phoneSegRow.implicitWidth + 12
                            radius: 10
                            color: !card.isLocalPc ? Theme.primary : "transparent"
                            border.width: Theme.focusVisible(phoneSeg) ? 2 : 0
                            border.color: Theme.primary
                            activeFocusOnTab: card.sourceSwitch
                            Accessible.role: Accessible.Button
                            Accessible.name: qsTr("Phone")
                            Accessible.checkable: true
                            Accessible.checked: !card.isLocalPc
                            Accessible.onPressAction: card.switchSource("phone")
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    card.switchSource("phone")
                                    event.accepted = true
                                }
                            }
                            Behavior on color { ColorAnimation { duration: 150 } }
                            Row {
                                id: phoneSegRow
                                anchors.centerIn: parent
                                spacing: 4
                                Icon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: Theme.iconXs
                                    name: Icons.phone
                                    color: !card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                                }
                                Txt {
                                    id: phoneSegLabel
                                    objectName: "sourceWordPhone"
                                    visible: headerBar.sourceWords
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "caption"
                                    size: 10
                                    weight: 600
                                    color: !card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                                    text: qsTr("Phone")
                                }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: card.switchSource("phone") }
                        }

                        Rectangle {
                            id: pcSeg
                            height: 20
                            width: pcSegRow.implicitWidth + 12
                            radius: 10
                            color: card.isLocalPc ? Theme.primary : "transparent"
                            border.width: Theme.focusVisible(pcSeg) ? 2 : 0
                            border.color: Theme.primary
                            activeFocusOnTab: card.sourceSwitch
                            Accessible.role: Accessible.Button
                            Accessible.name: qsTr("This PC")
                            Accessible.checkable: true
                            Accessible.checked: card.isLocalPc
                            Accessible.onPressAction: card.switchSource("local")
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    card.switchSource("local")
                                    event.accepted = true
                                }
                            }
                            Behavior on color { ColorAnimation { duration: 150 } }
                            Row {
                                id: pcSegRow
                                anchors.centerIn: parent
                                spacing: 4
                                Icon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: Theme.iconXs
                                    name: Icons.desktop
                                    color: card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                                }
                                Txt {
                                    id: pcSegLabel
                                    visible: headerBar.sourceWords
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "caption"
                                    size: 10
                                    weight: 600
                                    color: card.isLocalPc ? Theme.primaryContent : Theme.surfaceContentVariant
                                    text: qsTr("PC")
                                }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: card.switchSource("local") }
                        }
                    }
                }

                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    // What's left, never more: it used to keep 36 px even with
                    // none left and ran under the buttons.
                    width: Math.max(0, parent.width - eqBars.width - sourcePill.width - 12)
                    visible: width >= 24
                    role: "caption"
                    weight: 600
                    color: card.playing ? Theme.primary : Theme.surfaceContentVariant
                    text: card.app.length > 0 ? card.app : qsTr("Now playing")
                    elide: Text.ElideRight
                }
            }

            Row {
                id: rightHeaderActions
                objectName: "headerActions"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                IconButton {
                    objectName: "openSourceAppBtn"
                    visible: card.canOpenSourceApp && Preferences.mediaShowOpenApp
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    iconPath: Icons.openExternal
                    iconColor: Theme.surfaceContentVariant
                    label: card.openAppLabel
                    onClicked: card.openSourceApp()
                }

                // Play on phone: this PC's player, on the phone (streamed, or in the service's app).
                IconButton {
                    objectName: "playOnPhoneBtn"
                    visible: card.isLocalPc && MediaList.playOnPhoneName !== "" && !headerBar.extrasStepAside
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    iconPath: Icons.phone
                    iconColor: Theme.surfaceContentVariant
                    label: qsTr("Play on %1").arg(MediaList.playOnPhoneName)
                    onClicked: card.send("play_on_phone")
                }

                // Kept with Plain Now playing only while the Artwork colours are on, to turn them off.
                IconButton {
                    objectName: "artworkSyncBtn"
                    visible: !Theme.graphite && (!card.plain || Theme.isArtworkSeed) && !headerBar.extrasStepAside
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    tonal: Theme.isArtworkSeed
                    iconPath: Icons.colorSwatch
                    iconColor: Theme.isArtworkSeed ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                    label: Theme.isArtworkSeed
                        ? qsTr("Artwork color sync is on (click to turn off)")
                        : qsTr("Sync app colors & blur to playing artwork")
                    onClicked: {
                        Preferences.seed = Theme.isArtworkSeed ? "wallpaper" : "artwork"
                    }
                }

                IconButton {
                    objectName: "playersListBtn"
                    visible: card.canList
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    tonal: card.listView
                    iconPath: Icons.listBullets
                    iconColor: card.listView ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                    label: card.listView ? qsTr("Show one player") : qsTr("Show all players")
                    Accessible.checkable: true
                    Accessible.checked: card.listView
                    onClicked: Preferences.mediaView = card.listView ? "player" : "list"
                }

                IconButton {
                    objectName: "expandMediaBtn"
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    iconPath: card.expandedShown ? Icons.chevronUp : Icons.chevronDown
                    iconColor: Theme.surfaceContentVariant
                    label: Preferences.mediaLayout === "controls"
                        ? (card.expandedShown ? qsTr("Hide volume") : qsTr("Show volume"))
                        : (card.expandedShown ? qsTr("Compact player") : qsTr("More controls"))
                    onClicked: card.toggleExpanded()
                }
            }
        }

        // ---- This PC's players, when it has several: pick the one to control (#665) ----
        NowPlayingChips {
            card: card
            width: parent.width
            height: chipFlow.height
            visible: card.isLocalPc && card.pcPlayers.length > 1 && !card.listView

            Flow {
                id: chipFlow
                width: parent.width
                spacing: 6

                // Where a dragged button would land: its place among the others,
                // counted in reading order from the pointer at (px, py).
                function dropIndex(dragged, px, py) {
                    let before = 0
                    for (let i = 0; i < chipRepeater.count; i++) {
                        const other = chipRepeater.itemAt(i)
                        if (!other || other === dragged)
                            continue
                        const rowAbove = other.y + other.height <= py
                        const sameRow = py >= other.y && py < other.y + other.height
                        // Reading order runs right to left when mirrored.
                        const centre = other.x + other.width / 2
                        if (rowAbove || (sameRow && (LayoutMirroring.enabled ? centre > px : centre < px)))
                            before++
                    }
                    return before
                }

                Repeater {
                    id: chipRepeater
                    model: card.isLocalPc && card.pcPlayers.length > 1 && !card.listView ? card.pcPlayers : []
                    delegate: Rectangle {
                        id: playerChip
                        required property var modelData
                        required property int index
                        readonly property bool current: modelData.id === card.playerId
                        readonly property string name: modelData.app && modelData.app.length > 0 ? modelData.app : qsTr("Now playing")
                        height: 24
                        width: Math.min(card.width, chipRow.implicitWidth + 20)
                        radius: 12
                        color: current ? Theme.primary
                            : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, chipHover.hovered ? 0.14 : 0.08)
                        border.width: Theme.focusVisible(playerChip) ? 2 : 0
                        border.color: Theme.primary
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: name
                        Accessible.checkable: true
                        Accessible.checked: current
                        Accessible.description: card.arrangePlayers ? qsTr("Drag it, or press Ctrl and an arrow key, to move it.") : ""
                        Accessible.onPressAction: card.playerSelected(modelData.id)
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                card.playerSelected(modelData.id)
                                event.accepted = true
                            } else if (card.arrangePlayers && (event.modifiers & Qt.ControlModifier)
                                       && (event.key === Qt.Key_Left || event.key === Qt.Key_Right)) {
                                // Towards the arrow: the chips run right to left when mirrored.
                                const back = (event.key === Qt.Key_Left) !== LayoutMirroring.enabled
                                const to = playerChip.index + (back ? -1 : 1)
                                if (to >= 0 && to < chipRepeater.count) {
                                    card.chipFocusAfterMove = modelData.id
                                    card.playerMoved(modelData.id, to)
                                }
                                event.accepted = true
                            }
                        }
                        Component.onCompleted: {
                            if (card.chipFocusAfterMove === modelData.id) {
                                card.chipFocusAfterMove = ""
                                forceActiveFocus(Qt.TabFocusReason)
                            }
                        }

                        // Dragged in a custom order: it follows the pointer above the
                        // others, which stay put until it's dropped.
                        z: chipDrag.active ? 2 : 0
                        opacity: chipDrag.active ? 0.85 : 1
                        transform: Translate {
                            x: chipDrag.active ? chipDrag.activeTranslation.x : 0
                            y: chipDrag.active ? chipDrag.activeTranslation.y : 0
                        }
                        readonly property real pointerX: x + width / 2 + (chipDrag.active ? chipDrag.activeTranslation.x : 0)
                        readonly property real pointerY: y + height / 2 + (chipDrag.active ? chipDrag.activeTranslation.y : 0)
                        DragHandler {
                            id: chipDrag
                            objectName: "chipDrag"
                            enabled: card.arrangePlayers
                            target: null
                            onActiveChanged: {
                                card.chipDragging = active
                                if (active) {
                                    dropMarker.at = chipFlow.dropIndex(playerChip, playerChip.pointerX, playerChip.pointerY)
                                    dropMarker.dragged = playerChip
                                    return
                                }
                                // The translation is gone once the drag ends: use where it last pointed.
                                const to = dropMarker.at
                                dropMarker.dragged = null
                                dropMarker.at = -1
                                if (to >= 0 && to !== playerChip.index)
                                    card.playerMoved(playerChip.modelData.id, to)
                            }
                            onActiveTranslationChanged: {
                                if (active)
                                    dropMarker.at = chipFlow.dropIndex(playerChip, playerChip.pointerX, playerChip.pointerY)
                            }
                        }
                        Row {
                            id: chipRow
                            anchors.centerIn: parent
                            spacing: 5
                            Rectangle {
                                visible: playerChip.modelData.playing
                                anchors.verticalCenter: parent.verticalCenter
                                width: 6; height: 6; radius: 3
                                color: playerChip.current ? Theme.primaryContent : Theme.primary
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                width: Math.min(implicitWidth, card.width - 40)
                                role: "caption"
                                size: 11
                                weight: 600
                                elide: Text.ElideRight
                                color: playerChip.current ? Theme.primaryContent : Theme.surfaceContent
                                text: playerChip.name
                            }
                        }
                        HoverHandler { id: chipHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: card.playerSelected(playerChip.modelData.id) }
                    }
                }
            }

            // Where the dragged button will land.
            Rectangle {
                id: dropMarker
                property Item dragged: null
                property int at: -1
                readonly property var others: {
                    const list = []
                    for (let i = 0; i < chipRepeater.count; i++) {
                        const it = chipRepeater.itemAt(i)
                        if (it && it !== dragged)
                            list.push(it)
                    }
                    return list
                }
                readonly property Item next: dragged && at >= 0 && at < others.length ? others[at] : null
                readonly property Item last: others.length > 0 ? others[others.length - 1] : null
                visible: dragged !== null && (next !== null || last !== null)
                width: 2
                height: 20
                radius: 1
                color: Theme.primary
                // Before the chip it lands in front of: on its right when mirrored.
                x: LayoutMirroring.enabled
                    ? (next ? next.x + next.width + 2 : (last ? last.x - 4 : 0))
                    : (next ? next.x - 4 : (last ? last.x + last.width + 2 : 0))
                y: (next ? next.y : (last ? last.y : 0)) + 2
            }
        }

        // ---- Main track row (cover + metadata + inline controls when compact) ----
        NowPlayingTrack {
            id: trackInfo
            card: card
            property alias trackSwitchAnim: trackSwitchAnim
            width: parent.width
            height: Math.max(cover.height, metaCol.height)

            Rectangle {
                id: cover
                width: card.showExpandedControls ? 64 : 46
                height: width
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                radius: card.showExpandedControls ? Theme.radiusMd : Theme.radiusSm
                color: (card.art.length > 0 && artwork.status === Image.Ready) ? "transparent" : Theme.secondaryContainer
                scale: card.playing ? 1.0 : 0.95
                Behavior on width {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { duration: 220; easing.type: Easing.OutCubic }
                }
                Behavior on scale {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { duration: 200; easing.type: Easing.OutBack }
                }

                Icon {
                    anchors.centerIn: parent
                    size: card.showExpandedControls ? Theme.iconXl : Theme.iconMd
                    visible: !(card.art.length > 0 && artwork.status === Image.Ready)
                    name: Icons.music
                    color: Theme.secondaryContainerContent
                }
                RoundedImage {
                    id: artwork
                    anchors.fill: parent
                    radius: cover.radius
                    source: card.art
                    sourceSize: Qt.size(160, 160)
                }
                Accessible.role: Accessible.Button
                Accessible.name: card.canOpenSourceApp
                    ? card.openAppLabel
                    : (card.expandedShown ? qsTr("Compact player") : qsTr("More controls"))
                Accessible.onPressAction: card.canOpenSourceApp ? card.openSourceApp() : card.toggleExpanded()
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: card.canOpenSourceApp ? card.openSourceApp() : card.toggleExpanded()
                }
            }

            Column {
                id: metaCol
                objectName: "mediaMetaColumn"
                anchors.left: cover.right
                anchors.leftMargin: 11
                anchors.right: compactControls.visible ? compactControls.left : parent.right
                anchors.rightMargin: compactControls.visible ? 6 : 0
                anchors.verticalCenter: parent.verticalCenter
                spacing: card.showExpandedControls ? 3 : 1
                transform: Translate { id: metaSlide; x: 0 }
                activeFocusOnTab: card.canOpenSourceApp
                Accessible.role: card.canOpenSourceApp ? Accessible.Button : Accessible.Grouping
                Accessible.name: card.canOpenSourceApp ? card.openAppLabel : ""
                Accessible.onPressAction: if (card.canOpenSourceApp) card.openSourceApp()
                Keys.onPressed: (event) => {
                    if (card.canOpenSourceApp
                        && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                        card.openSourceApp()
                        event.accepted = true
                    }
                }

                HoverHandler {
                    enabled: card.canOpenSourceApp
                    cursorShape: card.canOpenSourceApp ? Qt.PointingHandCursor : Qt.ArrowCursor
                }
                TapHandler {
                    enabled: card.canOpenSourceApp
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: card.openSourceApp()
                }

                ParallelAnimation {
                    id: trackSwitchAnim
                    NumberAnimation {
                        target: metaCol
                        property: "opacity"
                        from: 0.25
                        to: 1.0
                        duration: 210
                        easing.type: Easing.OutCubic
                    }
                    NumberAnimation {
                        target: metaSlide
                        property: "x"
                        from: 8
                        to: 0
                        duration: 220
                        easing.type: Easing.OutCubic
                    }
                }

                Txt {
                    width: parent.width
                    role: "title"
                    size: card.showExpandedControls ? 14 : 13
                    text: card.title.length > 0 ? card.title : card.app
                    elide: Text.ElideRight
                    maximumLineCount: card.showExpandedControls ? 2 : 1
                    wrapMode: card.showExpandedControls ? Text.WordWrap : Text.NoWrap
                }
                Txt {
                    width: parent.width
                    visible: card.artist.length > 0
                    role: "bodySmall"
                    size: card.showExpandedControls ? 12 : 11
                    muted: true
                    text: card.artist
                    elide: Text.ElideRight
                }
            }

            // Inline compact transport controls (shown when compact; -10s/+10s appear in Controls/Full)
            Row {
                id: compactControls
                objectName: "compactMediaControls"
                // Media controls keep their order in a right-to-left language.
                layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
                visible: !card.showExpandedControls
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.skipPrevious
                    label: qsTr("Previous")
                    enabled: card.canPrevious
                    onClicked: card.send("previous")
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 40; height: 40
                    iconSize: Theme.iconLg
                    iconFilled: true
                    iconOpticalX: card.playing ? 0 : 1
                    tonal: true
                    iconPath: card.playing ? Icons.pause : Icons.play
                    label: card.playing ? qsTr("Pause") : qsTr("Play")
                    enabled: card.playing ? card.canPause : card.canPlay
                    onClicked: card.send(card.playing ? "pause" : "play")
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.skipNext
                    label: qsTr("Next")
                    enabled: card.canNext
                    onClicked: card.send("next")
                }
            }
        }

        // ---- Animated Seek bar with traveling shimmer & glowing playhead ----
        // A player with no length (a movie player, a live stream) shows no bar,
        // but the row keeps its room so the buttons stay put between sources (#864).
        NowPlayingProgress {
            id: progressRow
            card: card
            property alias seek: seek
            readonly property bool shown: card.duration > 0
            // The seek bar and its times run left to right in every language.
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            width: parent.width
            height: bar.height + spacing + timeRow.height
            spacing: 2

            Item {
                id: bar
                visible: progressRow.shown
                width: parent.width
                height: card.showExpandedControls ? 16 : 13
                activeFocusOnTab: card.canSeek
                Accessible.role: Accessible.Slider
                Accessible.name: qsTr("Playback position")
                Keys.onPressed: (event) => {
                    if (!card.canSeek || card.duration <= 0) return
                    if (event.key === Qt.Key_Left) {
                        card.skipBy(-5000)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Right) {
                        card.skipBy(5000)
                        event.accepted = true
                    }
                }
                readonly property real fraction: card.duration > 0 ? Math.max(0, Math.min(1, card.shown / card.duration)) : 0
                readonly property bool activeHover: card.canSeek && (seek.containsMouse || seek.pressed || Theme.focusVisible(bar))

                Rectangle {
                    id: track
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    height: bar.activeHover ? 7 : 4.5
                    radius: height / 2
                    color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.16 : 0.12)
                    Behavior on height {
                        enabled: !Theme.reduceMotion
                        NumberAnimation { duration: 150; easing.type: Easing.OutBack }
                    }

                    Rectangle {
                        id: progressFill
                        width: Math.max(parent.height, parent.width * bar.fraction)
                        visible: bar.fraction > 0
                        height: parent.height
                        radius: parent.radius
                        color: Theme.primary
                    }
                }

                Rectangle {
                    id: seekThumb
                    visible: card.canSeek
                    scale: bar.activeHover ? (seek.pressed ? 1.22 : 1.0) : (card.playing ? 0.65 : 0.0)
                    opacity: bar.activeHover ? 1.0 : (card.playing ? 0.85 : 0.0)
                    x: Math.max(0, Math.min(bar.width - width, (bar.width * bar.fraction) - width / 2))
                    anchors.verticalCenter: parent.verticalCenter
                    width: 12; height: 12; radius: 6
                    color: Theme.primary
                    border.width: 2
                    border.color: Theme.surface
                    Behavior on scale {
                        enabled: !Theme.reduceMotion
                        NumberAnimation { duration: 150; easing.type: Easing.OutBack }
                    }
                    Behavior on opacity {
                        enabled: !Theme.reduceMotion
                        NumberAnimation { duration: 120 }
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: -3
                    radius: Theme.radiusXs + 3
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.primary
                    visible: Theme.focusVisible(bar)
                }

                MouseArea {
                    id: seek
                    anchors.fill: parent
                    anchors.margins: -4
                    enabled: card.canSeek
                    hoverEnabled: true
                    cursorShape: card.canSeek ? Qt.PointingHandCursor : Qt.ArrowCursor
                    function at(x) { return Math.max(0, Math.min(1, (x - 4) / bar.width)) * card.duration }
                    onPressed: (mouse) => card.dragTo = at(mouse.x)
                    onPositionChanged: (mouse) => { if (pressed) card.dragTo = at(mouse.x) }
                    onReleased: (mouse) => {
                        card.send("seek", Math.round(at(mouse.x)))
                        card.dragTo = -1
                    }
                    onCanceled: card.dragTo = -1
                }
            }

            Item {
                id: timeRow
                visible: progressRow.shown
                width: parent.width
                height: elapsedText.height
                Txt { id: elapsedText; role: "caption"; size: 10; muted: true; text: card.clockFromSec(card.shownSeconds) }
                // Remaining, the whole length, or both (#658); a click goes to the next.
                Txt {
                    id: timeText
                    readonly property string mode: ["remaining", "total", "both"].indexOf(Preferences.mediaTime) >= 0
                        ? Preferences.mediaTime : "remaining"
                    readonly property string remaining: "-" + card.clockFromSec(card.remainingSeconds)
                    readonly property string total: card.clockFromSec(Math.floor(card.duration / 1000))
                    anchors.right: parent.right
                    role: "caption"
                    size: 10
                    muted: !timeMouse.containsMouse
                    text: mode === "total" ? total : mode === "both" ? remaining + " / " + total : remaining
                    Accessible.role: Accessible.Button
                    Accessible.name: qsTr("Time shown: %1. Click to switch").arg(text)
                    Accessible.onPressAction: timeText.next()
                    function next() {
                        Preferences.mediaTime = mode === "remaining" ? "total" : mode === "total" ? "both" : "remaining"
                    }
                    MouseArea {
                        id: timeMouse
                        anchors.fill: parent
                        anchors.margins: -4
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: timeText.next()
                    }
                }
            }
        }

        // ---- Expanded transport + volume + audio output controls ----
        NowPlayingExpandedControls {
            id: expandedControls
            card: card
            property alias volMouse: volMouse
            objectName: "expandedMediaControls"
            width: parent.width
            spacing: 8
            visible: card.showExpandedControls
            opacity: card.showExpandedControls ? 1.0 : 0.0
            Behavior on opacity {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
            }

            Row {
                objectName: "expandedTransportRow"
                // Media controls keep their order in a right-to-left language.
                layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 10

                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.rewind10
                    label: qsTr("Rewind 10 seconds")
                    enabled: card.canSeek && card.duration > 0
                    onClicked: card.skipBy(-10000)
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.skipPrevious
                    label: qsTr("Previous")
                    enabled: card.canPrevious
                    onClicked: card.send("previous")
                }
                IconButton {
                    id: playPause
                    anchors.verticalCenter: parent.verticalCenter
                    width: 40; height: 40
                    iconSize: Theme.iconLg
                    iconFilled: true
                    iconOpticalX: card.playing ? 0 : 1
                    tonal: true
                    iconPath: card.playing ? Icons.pause : Icons.play
                    label: card.playing ? qsTr("Pause") : qsTr("Play")
                    enabled: card.playing ? card.canPause : card.canPlay
                    onClicked: card.send(card.playing ? "pause" : "play")
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.skipNext
                    label: qsTr("Next")
                    enabled: card.canNext
                    onClicked: card.send("next")
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36; height: 36
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconPath: Icons.forward10
                    label: qsTr("Forward 10 seconds")
                    enabled: card.canSeek && card.duration > 0
                    onClicked: card.skipBy(10000)
                }
            }

            // Inline Volume slider + Phone Speaker audio routing pill
            Item {
                objectName: "mediaVolumeRow"
                visible: card.showVolumeBar
                width: parent.width
                height: 32

                IconButton {
                    id: muteBtn
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    iconFilled: card.currentMuted
                    iconPath: card.currentMuted ? Icons.soundOff : Icons.speaker
                    label: card.currentMuted ? qsTr("Unmute") : qsTr("Mute")
                    onClicked: card.send("mute", card.currentVolume)
                }

                Item {
                    id: volBar
                    anchors.left: muteBtn.right
                    anchors.leftMargin: 6
                    anchors.right: speakerRoutePill.left
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    height: 16
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Slider
                    Accessible.name: qsTr("Volume")
                    Accessible.description: card.currentVolume + "%"
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Left || event.key === Qt.Key_Down) {
                            const next = Math.max(0, card.currentVolume - 5)
                            card.dragVolume = next
                            card.send("volume", next)
                            volSettleTimer.restart()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up) {
                            const next = Math.min(100, card.currentVolume + 5)
                            card.dragVolume = next
                            card.send("volume", next)
                            volSettleTimer.restart()
                            event.accepted = true
                        }
                    }
                    readonly property real volFraction: card.currentMuted ? 0 : Math.max(0, Math.min(1, card.currentVolume / 100))

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        height: volMouse.containsMouse || volMouse.pressed || Theme.focusVisible(volBar) ? 6 : 4
                        radius: height / 2
                        color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.16 : 0.12)
                        Behavior on height { NumberAnimation { duration: 120 } }

                        Rectangle {
                            width: parent.width * volBar.volFraction
                            height: parent.height
                            radius: parent.radius
                            color: Theme.primary
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: -3
                        radius: Theme.radiusXs + 3
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primary
                        visible: Theme.focusVisible(volBar)
                    }

                    Timer {
                        id: volSettleTimer
                        interval: 400
                        onTriggered: card.dragVolume = -1
                    }

                    MouseArea {
                        id: volMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        function levelAt(x) { return Math.round(Math.max(0, Math.min(1, x / volBar.width)) * 100) }
                        onPressed: (mouse) => {
                            volSettleTimer.stop()
                            card.dragVolume = levelAt(mouse.x)
                        }
                        onPositionChanged: (mouse) => { if (pressed) card.dragVolume = levelAt(mouse.x) }
                        onReleased: (mouse) => {
                            const lvl = levelAt(mouse.x)
                            card.dragVolume = lvl
                            card.send("volume", lvl)
                            volSettleTimer.restart()
                        }
                        onCanceled: card.dragVolume = -1
                    }
                }

                Rectangle {
                    id: speakerRoutePill
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    height: 22
                    width: speakerRouteRow.implicitWidth + 12
                    radius: 11
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: Preferences.streamPcAudioToPhone ? qsTr("Phone speaker") : qsTr("PC speaker")
                    Accessible.checkable: true
                    Accessible.checked: Preferences.streamPcAudioToPhone
                    Accessible.onPressAction: Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone
                            event.accepted = true
                        }
                    }
                    color: Preferences.streamPcAudioToPhone
                        ? Theme.secondaryContainer
                        : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.10 : 0.07)
                    border.width: Theme.focusVisible(speakerRoutePill) ? 2 : (Preferences.streamPcAudioToPhone ? 1 : 0)
                    border.color: Theme.primary

                    Row {
                        id: speakerRouteRow
                        anchors.centerIn: parent
                        spacing: 4
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: Preferences.streamPcAudioToPhone ? Icons.phone : Icons.speaker
                            color: Preferences.streamPcAudioToPhone ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "caption"
                            size: 10
                            weight: 600
                            color: Preferences.streamPcAudioToPhone ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                            text: Preferences.streamPcAudioToPhone ? qsTr("Phone speaker") : qsTr("PC speaker")
                        }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone }
                }
            }
        }

        // ---- Interactive Carousel Pager Dots when both Phone and PC have active media ----
        NowPlayingSourceDots {
            id: sourcePagerDots
            card: card
            anchors.horizontalCenter: parent.horizontalCenter
            visible: card.sourceSwitch
            spacing: 0
            height: 7

            Item {
                id: phoneDot
                objectName: "sourceDotPhone"
                anchors.verticalCenter: parent.verticalCenter
                width: phoneDotPill.width + 10
                height: 16
                activeFocusOnTab: card.sourceSwitch && visible && enabled
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Show phone media")
                Accessible.checkable: true
                Accessible.checked: !card.isLocalPc
                Accessible.onPressAction: {
                    if (card.sourceSwitch)
                        card.switchSource("phone")
                }
                Keys.onPressed: (event) => {
                    if (card.sourceSwitch
                        && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                        card.switchSource("phone")
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    radius: 8
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.primary
                    visible: Theme.focusVisible(phoneDot)
                }
                Rectangle {
                    id: phoneDotPill
                    anchors.centerIn: parent
                    width: !card.isLocalPc ? 14 : 5.5
                    height: 5.5
                    radius: 2.75
                    color: !card.isLocalPc
                        ? Theme.primary
                        : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.28)
                    Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 180 } }
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: card.switchSource("phone") }
            }

            Item {
                id: pcDot
                objectName: "sourceDotPc"
                anchors.verticalCenter: parent.verticalCenter
                width: pcDotPill.width + 10
                height: 16
                activeFocusOnTab: card.sourceSwitch && visible && enabled
                Accessible.role: Accessible.Button
                Accessible.name: qsTr("Show PC media")
                Accessible.checkable: true
                Accessible.checked: card.isLocalPc
                Accessible.onPressAction: {
                    if (card.sourceSwitch)
                        card.switchSource("local")
                }
                Keys.onPressed: (event) => {
                    if (card.sourceSwitch
                        && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                        card.switchSource("local")
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    radius: 8
                    color: "transparent"
                    border.width: 2
                    border.color: Theme.primary
                    visible: Theme.focusVisible(pcDot)
                }
                Rectangle {
                    id: pcDotPill
                    anchors.centerIn: parent
                    width: card.isLocalPc ? 14 : 5.5
                    height: 5.5
                    radius: 2.75
                    color: card.isLocalPc
                        ? Theme.primary
                        : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.28)
                    Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 180 } }
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: card.switchSource("local") }
            }
        }
        }

        // ---- Every other player, in the list view (#869, #1109) ----
        NowPlayingOtherPlayers {
            id: otherSection
            card: card
            activeSection: activeSection
            contentCol: contentCol
            otherModel: otherModel
            objectName: "otherPlayersSection"
            visible: card.listView && otherModel.count > 0
            width: parent.width
            y: card.activeAtBottom ? 0 : (activeSection.implicitHeight + contentCol.spacing)
            spacing: 6

            Rectangle {
                visible: !card.activeAtBottom
                width: parent.width
                height: 1
                color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.10)
            }

            Item {
                width: parent.width
                height: otherList.height

                ListView {
                    id: otherList
                    objectName: "otherPlayersList"
                    readonly property int rowHeight: 48
                    width: parent.width
                    height: Math.min(count, card.listMaxRows) * rowHeight
                    model: otherModel
                    interactive: count > card.listMaxRows
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    Accessible.role: Accessible.List
                    Accessible.name: qsTr("Other players")

                    delegate: Rectangle {
                        id: otherRow
                        required property string device
                        required property string playerId
                        required property string app
                        required property string title
                        required property string deviceName
                        required property string art
                        required property bool playing
                        required property bool canPlay
                        required property bool canPause
                        readonly property bool rowPlaying: playing
                        readonly property string appName: app.length > 0 ? app : qsTr("Now playing")
                        readonly property string name: title.length > 0 ? title : appName
                        readonly property string where: device === "local"
                            ? qsTr("This PC")
                            : (deviceName.length > 0 ? deviceName : qsTr("Phone"))
                        function pick() { card.listPlayerPicked(device, playerId) }

                        width: ListView.view.width
                        height: otherList.rowHeight
                        radius: Theme.radiusSm
                        color: rowMouse.containsMouse
                            ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.08 : 0.06)
                            : "transparent"
                        border.width: Theme.focusVisible(otherRow) ? 2 : 0
                        border.color: Theme.primary
                        activeFocusOnTab: true
                        Accessible.role: Accessible.Button
                        Accessible.name: [otherRow.name, qsTr("%1 on %2").arg(otherRow.appName).arg(otherRow.where),
                            otherRow.rowPlaying ? qsTr("Playing") : qsTr("Paused")].join(", ")
                        Accessible.onPressAction: otherRow.pick()
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                otherRow.pick()
                                event.accepted = true
                            }
                        }

                        // Under the content, so the row's play button keeps its own clicks.
                        MouseArea {
                            id: rowMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: otherRow.pick()
                        }

                        Rectangle {
                            id: rowCover
                            anchors.left: parent.left
                            anchors.leftMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            width: 36
                            height: 36
                            radius: Theme.radiusSm
                            color: rowArt.status === Image.Ready ? "transparent" : Theme.secondaryContainer
                            Icon {
                                anchors.centerIn: parent
                                size: 18
                                visible: rowArt.status !== Image.Ready
                                name: Icons.music
                                color: Theme.secondaryContainerContent
                            }
                            RoundedImage {
                                id: rowArt
                                anchors.fill: parent
                                radius: rowCover.radius
                                source: otherRow.art
                                sourceSize: Qt.size(72, 72)
                            }
                        }

                        Column {
                            anchors.left: rowCover.right
                            anchors.leftMargin: 10
                            anchors.right: rowPlayBtn.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 1

                            Row {
                                width: parent.width
                                spacing: 6
                                // Static bars on a playing row: the highlight, without motion.
                                Row {
                                    id: rowBars
                                    visible: otherRow.rowPlaying
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: 2
                                    height: 10
                                    Repeater {
                                        model: [6, 10, 8]
                                        delegate: Rectangle {
                                            required property int modelData
                                            anchors.bottom: parent.bottom
                                            width: 2.5
                                            height: modelData
                                            radius: 1.25
                                            color: Theme.primary
                                        }
                                    }
                                }
                                Txt {
                                    width: parent.width - (rowBars.visible ? rowBars.width + parent.spacing : 0)
                                    role: "title"
                                    size: 12
                                    color: otherRow.rowPlaying ? Theme.primary : Theme.surfaceContent
                                    text: otherRow.name
                                    elide: Text.ElideRight
                                }
                            }
                            Txt {
                                width: parent.width
                                role: "caption"
                                size: 11
                                muted: true
                                text: qsTr("%1 · %2").arg(otherRow.appName).arg(otherRow.where)
                                elide: Text.ElideRight
                            }
                        }

                        IconButton {
                            id: rowPlayBtn
                            objectName: "rowPlayButton"
                            anchors.right: parent.right
                            anchors.rightMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            width: 32; height: 32
                            iconSize: Theme.iconMd
                            iconFilled: true
                            iconOpticalX: otherRow.rowPlaying ? 0 : 1
                            tonal: true
                            iconPath: otherRow.rowPlaying ? Icons.pause : Icons.play
                            label: otherRow.rowPlaying ? qsTr("Pause %1").arg(otherRow.name) : qsTr("Play %1").arg(otherRow.name)
                            enabled: otherRow.rowPlaying ? otherRow.canPause : otherRow.canPlay
                            onClicked: MediaList.command(otherRow.device, otherRow.playerId,
                                otherRow.rowPlaying ? "pause" : "play", 0)
                        }
                    }
                }

                ScrollRail {
                    flick: otherList
                    inset: 0
                }
            }

            Rectangle {
                visible: card.activeAtBottom
                width: parent.width
                height: 1
                color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.10)
            }
        }
    }
}
