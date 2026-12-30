// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQuick.Shapes
import app.nectarlink

// One card on an arranged Home (#476): the surface, a header with the card's
// title, its own actions and a "…" menu (shown while arranging; the menu also
// opens on right-click anywhere on the card, the Menu key and Shift+F10), and in edit mode a
// dashed outline with size and Hide controls. The card's content goes
// inside. In edit mode the content stays live but takes no input, the card
// itself takes the keys (HomeLayoutController.handleKey), it can be dragged
// from anywhere, and its side and bottom edges and its corner resize it.
//
// A HomeGrid places it: declare it as one of the grid's children.
FocusScope {
    id: frame
    required property string cardId
    property HomeLayoutController controller
    property string title: controller ? controller.title(cardId) : ""
    // The phone card: the hero colors.
    property bool hero: false
    // The content has a header of its own (the call, the webcam): the
    // card's title shows only while arranging.
    property bool ownHeader: false
    // Whether the card can show at all right now (LocalSend: someone near).
    property bool available: true
    // Nothing to show right now (Now playing: nothing plays). With "Hide when
    // nothing plays" on, it takes no space.
    property bool idle: false
    // What the faded card says in edit mode while it's not showing.
    property string restingNote: ""
    property int padding: 16
    // A video plays in it: it's never drawn into a picture on its way.
    property bool video: false
    property alias headerActions: actionRow.data
    default property alias content: body.data

    readonly property var cardData: controller ? controller.card(cardId) : null
    readonly property var spec: controller ? controller.spec(cardId) : ({ sizes: [], wide: false, hideable: false })
    readonly property string size: cardData ? cardData.size : "m"
    readonly property bool editing: controller ? controller.editing : false
    readonly property bool picked: controller ? controller.picked === cardId : false
    // Out of the way right now: takes no space outside edit mode.
    readonly property bool resting: !available || (idle && cardData !== null && cardData.autoHide === true)
    // Shown inside another card instead (Now playing in the phone card).
    readonly property bool folded: controller !== null && controller.folded(cardId)
    readonly property bool shown: cardData !== null && cardData.hidden !== true && !folded && (editing || !resting)
    readonly property bool fresh: cardData !== null && cardData["new"] === true
    readonly property color ink: hero ? Theme.heroContent : Theme.surfaceContent
    // Where the grid puts it.
    readonly property var slot: parent && parent.slots ? parent.slots[cardId] : undefined
    readonly property bool menuOpen: controller !== null && controller.menuCard === cardId
    // The grid it's on (not the shelf it steps onto while it's put in order).
    readonly property Item homeGrid: parent && parent.heldId !== undefined ? parent : null
    // In your hand: moved (it follows the pointer) or resized.
    readonly property bool held: homeGrid !== null && homeGrid.heldId === cardId
    readonly property bool lifted: held && homeGrid.heldKind === "move"
    // A press that may become a drag.
    property point pressScene: Qt.point(0, 0)
    property bool dragging: false

    onRestingChanged: if (controller) controller.setIdle(cardId, resting)
    Component.onCompleted: {
        if (controller)
            controller.setIdle(cardId, resting)
        Qt.callLater(_place)
    }

    // The "…" menu at a point in the card.
    function openMenu(x, y, fromKeyboard) {
        if (controller)
            controller.menuRequested(cardId, frame, x, y, fromKeyboard)
    }

    visible: shown
    // One that comes up (a call, a transfer, one that's added) is in its place
    // and rises into it: it hasn't been anywhere it could glide from.
    property bool placed: false
    property bool arriving: false
    property real arrived: 1
    function _place() {
        if (!visible || placed)
            return
        placed = true
        if (!glides)
            return
        arriving = true
        arrived = 0
        arrival.start()
        if (!Theme.reduceMotion) {
            glideY.value += Theme.rowTravel
            glideY.kick()
        }
    }
    NumberAnimation {
        id: arrival
        target: frame
        property: "arrived"
        to: 1
        duration: Theme.reduceMotion ? Theme.fadeFast : Theme.fadeNormal
        // Late: the others have mostly made room, and in some themes they're
        // see-through.
        easing.type: Easing.InQuad
        onStopped: frame.arriving = false
    }
    // In your hand it follows the pointer; otherwise the grid places it, and
    // it glides there as everything large does.
    MotionSpring {
        id: glideX
        target: frame.lifted ? frame.homeGrid.heldPos.x : (frame.slot ? frame.slot.x : 0)
        feel: Theme.springMove
        restDistance: 0.25
        restSpeed: 5
        enabled: frame.glides && frame.placed
    }
    MotionSpring {
        id: glideY
        target: frame.lifted ? frame.homeGrid.heldPos.y
            : (frame.parent && frame.parent.tops && frame.parent.tops[frame.cardId] !== undefined ? frame.parent.tops[frame.cardId] : 0)
        feel: Theme.springMove
        restDistance: 0.25
        restSpeed: 5
        enabled: frame.glides && frame.placed
    }
    x: glideX.value
    y: glideY.value
    // One picture on its way: its text would tick from pixel to pixel. Not
    // while arranging, with handles and an outline around it.
    layer.enabled: (glideX.running || glideY.running || arriving) && !Theme.reduceMotion && !editing && !activeFocus && !video
    layer.smooth: true
    layer.textureSize: Qt.size(Math.round(width * Screen.devicePixelRatio), Math.round(height * Screen.devicePixelRatio))
    // Its lower edge goes along with the cards below that make room.
    onHeightChanged: edge.follow()
    onVisibleChanged: {
        edge.shown()
        if (!visible) {
            placed = false
            arrival.stop()
            arrived = 1
        } else {
            // Once the grid has said where.
            Qt.callLater(_place)
        }
    }
    HeightEdge {
        id: edge
        item: frame
        moves: frame.glides
    }
    // Its edge is as good as there: what stands at it, and the sizes that the
    // content goes down for, show then.
    readonly property bool opened: Math.abs(edge.value - height) < padding
    property real fitted: 1
    onOpenedChanged: {
        fit.stop()
        if (opened)
            fit.start()
        else
            fitted = 0
    }
    NumberAnimation {
        id: fit
        target: frame
        property: "fitted"
        to: 1
        duration: Theme.fadeFast
    }
    width: slot ? slot.w : (parent ? parent.width : 0)
    implicitHeight: surface.implicitHeight
    height: implicitHeight
    // One that arrives is under the ones that make room for it, which aren't
    // out of its place yet.
    z: picked || held ? 3 : (activeFocus ? 2 : (arriving ? 0 : 1))
    opacity: (editing && resting ? 0.6 : 1) * arrived
    scale: (picked || lifted) && !Theme.reduceMotion ? 1.02 : 1
    // An item with the focus can't leave the Tab order: it does once that's gone.
    activeFocusOnTab: (editing && shown) || activeFocus

    // No gliding while the pointer holds it: it moves with the pointer, and
    // a resized card's side stays under it.
    readonly property bool glides: parent !== null && parent.animating === true
                                   && !(held && homeGrid.pointerHeld)

    // A press on the card in Customize: past 6 px it's a drag.
    function pointerPressed(area, mouse) {
        forceActiveFocus(Qt.MouseFocusReason)
        pressScene = area.mapToItem(null, mouse.x, mouse.y)
        dragging = false
    }
    function pointerMoved(area, mouse) {
        if (!homeGrid)
            return
        const at = area.mapToItem(null, mouse.x, mouse.y)
        if (!dragging) {
            if (Math.hypot(at.x - pressScene.x, at.y - pressScene.y) < 6)
                return
            dragging = homeGrid.beginMove(cardId, pressScene)
            if (!dragging)
                return
        }
        homeGrid.moveHeld(at)
    }
    function pointerReleased(keep) {
        if (dragging && homeGrid)
            homeGrid.endHeld(keep)
        dragging = false
    }
    // An edge or the corner is taken: `edges` says which.
    function resizePressed(scene, edges) {
        forceActiveFocus(Qt.MouseFocusReason)
        dragging = homeGrid !== null && homeGrid.beginResize(cardId, scene, edges)
    }
    function resizeMoved(scene) {
        if (dragging && homeGrid)
            homeGrid.moveHeld(scene)
    }
    Behavior on opacity {
        enabled: !frame.arriving
        NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
    }
    Lively on scale {}

    Accessible.role: Accessible.Grouping
    Accessible.name: controller ? controller.accessibleName(cardId) : title
    Accessible.focusable: editing

    Keys.onPressed: (event) => {
        if (!controller)
            return
        // Esc while a card is dragged or resized puts it back.
        if (held) {
            if (event.key === Qt.Key_Escape)
                homeGrid.endHeld(false)
            event.accepted = true
            return
        }
        if (editing && (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) && controller.picked.length === 0) {
            if (frame.parent && frame.parent.focusNext) {
                frame.parent.focusNext(cardId, event.key === Qt.Key_Tab && !(event.modifiers & Qt.ShiftModifier) ? 1 : -1)
                event.accepted = true
            }
            return
        }
        event.accepted = controller.handleKey(cardId, event, frame)
    }

    // Customize: a press anywhere the controls aren't starts a drag (the
    // body has its own, above the content, below).
    MouseArea {
        id: backMover
        anchors.fill: parent
        visible: frame.editing
        preventStealing: true
        acceptedButtons: Qt.LeftButton
        cursorShape: frame.dragging ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onPressed: (mouse) => frame.pointerPressed(backMover, mouse)
        onPositionChanged: (mouse) => frame.pointerMoved(backMover, mouse)
        onReleased: frame.pointerReleased(true)
        onCanceled: frame.pointerReleased(false)
    }

    Rectangle {
        id: surface
        width: parent.width
        implicitHeight: column.implicitHeight + frame.padding * 2
        height: edge.value
        radius: frame.hero ? Theme.radiusXl : Theme.radiusLg
        color: frame.hero ? Theme.heroColor : Theme.homeCardColor
        border.width: frame.hero
            ? ((Theme.graphite || Theme.amoled || Theme.hiveAmoled) && !Theme.glass ? 1 : 0)
            : ((Theme.graphite || Theme.hive || Theme.fluent || Theme.ambientBlurActive || Theme.amoled) && !Theme.glass ? 1 : 0)
        border.color: frame.hero ? Theme.heroBorder : Theme.cardBorder
        Behavior on color { ColorAnimation { duration: Theme.fadeNormal } }

        GlassRim { radius: surface.radius }

        // Right-click anywhere the content doesn't take it; a long press on touch.
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: (eventPoint) => frame.openMenu(eventPoint.position.x, eventPoint.position.y, false)
        }
    }

    // Edit mode: a dashed outline (theme outline color, no dimming).
    Shape {
        anchors.fill: parent
        visible: frame.editing && !frame.picked
        opacity: frame.fitted
        layer.enabled: Theme.shapeLayers && visible
        layer.smooth: true
        ShapePath {
            strokeColor: Theme.outline
            strokeWidth: 1
            strokeStyle: ShapePath.DashLine
            dashPattern: [4, 3]
            fillColor: "transparent"
            PathRectangle {
                x: 0.5
                y: 0.5
                width: frame.width - 1
                height: frame.height - 1
                radius: surface.radius
            }
        }
    }

    // Once, when Add cards puts it on Home.
    function flash() {
        flashAnimation.restart()
    }
    Rectangle {
        id: flashRing
        objectName: "cardFlash"
        anchors.fill: parent
        anchors.margins: -4
        radius: surface.radius + 4
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        opacity: 0
        visible: opacity > 0
        NumberAnimation {
            id: flashAnimation
            target: flashRing
            property: "opacity"
            from: 1
            to: 0
            duration: Theme.reduceMotion ? 600 : 700
            easing.type: Easing.InQuad
        }
    }

    // Keyboard focus, or picked up to move.
    Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        radius: surface.radius + 4
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: frame.picked || (frame.editing && Theme.focusVisible(frame))
    }

    Item {
        width: frame.width
        height: edge.value
        clip: edge.running
        Column {
            id: column
            x: frame.padding
            y: frame.padding
            width: frame.width - frame.padding * 2
            spacing: 10
            // Arranging puts the sizes over what's in it, which goes down for them.
            Glides { moves: !frame.video }

            Item {
                id: header
                objectName: "cardHeader"
                width: parent.width
                // The device card shows the phone itself: its name in a header above
                // would say it twice and leave a strip of space. Arranging names it.
                visible: !(frame.hero || frame.ownHeader) || frame.editing
                // The card's own buttons drop to a line under the title when they
                // don't fit beside it (a narrow window, a long language, Graphite's
                // capitals), instead of running over the title and off the card.
                readonly property real lineHeight: 32
                // The "…" only takes room while arranging; otherwise the card's own
                // buttons sit at its right edge.
                readonly property real moreRoom: moreButton.visible ? moreButton.width + 4 : 0
                readonly property bool stacked: actionRow.visible
                    && actionRow.implicitWidth + moreRoom + 12 + Math.min(cardTitle.implicitWidth, 140) > width
                height: stacked ? lineHeight + 4 + actionRow.height : lineHeight

                Row {
                    id: titleRow
                    anchors.left: parent.left
                    y: Math.round((header.lineHeight - height) / 2)
                    // The room the title has, not the Row's own width: the Row's
                    // width comes from the title's, so tying the title to it made
                    // a loop that settled at nothing and every title vanished.
                    readonly property real room: Math.max(0, parent.width - (header.stacked ? 0 : actionRow.width) - header.moreRoom - 12)
                    spacing: 8
                    Txt {
                        id: cardTitle
                        objectName: "cardTitle"
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.max(0, Math.min(implicitWidth, titleRow.room - (newPill.visible ? newPill.width + titleRow.spacing : 0)))
                        role: "label"
                        muted: !frame.hero
                        color: frame.hero ? frame.ink : Theme.surfaceContentVariant
                        opacity: frame.hero ? 0.8 : 1
                        elide: Text.ElideRight
                        text: frame.title
                    }
                    NewPill {
                        id: newPill
                        anchors.verticalCenter: parent.verticalCenter
                        visible: frame.fresh
                    }
                    // A card with nothing to show, while arranging: what it's for,
                    // on the title's line, so it takes one line and not three.
                    Txt {
                        id: restingLine
                        objectName: "cardRestingNote"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: frame.editing && frame.resting && text.length > 0
                        width: Math.max(0, Math.min(implicitWidth, titleRow.room - cardTitle.width - titleRow.spacing
                                                    - (newPill.visible ? newPill.width + titleRow.spacing : 0)))
                        role: "caption"
                        weight: 600
                        // The ink: the accent is too faint on a dimmed card.
                        color: Theme.surfaceContent
                        elide: Text.ElideRight
                        text: frame.restingNote
                    }
                }
                Row {
                    id: actionRow
                    objectName: "cardActions"
                    // Placed by x and y, not by anchors that switch: a right
                    // anchor a binding turned off could stay on. Mirrored in a
                    // right-to-left language.
                    x: LayoutMirroring.enabled
                        ? (header.stacked ? header.width - width : header.moreRoom)
                        : (header.stacked ? 0 : header.width - header.moreRoom - width)
                    y: header.stacked ? header.lineHeight + 4 : Math.round((header.lineHeight - height) / 2)
                    spacing: 6
                    visible: !frame.editing
                    width: visible ? (header.stacked ? Math.min(implicitWidth, header.width) : implicitWidth) : 0
                    // Only when even a line of their own is too narrow.
                    clip: width < implicitWidth
                }
                IconButton {
                    id: moreButton
                    objectName: "cardMenuButton"
                    anchors.right: parent.right
                    anchors.rightMargin: -6
                    y: Math.round((header.lineHeight - height) / 2)
                    iconPath: Icons.more
                    iconColor: frame.hero ? frame.ink : Theme.surfaceContentVariant
                    label: qsTr("%1 options").arg(frame.title)
                    // Only while arranging (Customize); right-click, the Menu key
                    // and Shift+F10 open the card's menu at any time.
                    visible: frame.editing
                    onClicked: {
                        const at = moreButton.mapToItem(frame, 0, moreButton.height)
                        frame.openMenu(at.x, at.y, false)
                    }
                }
                // Touch PCs: a long press on the header opens the menu. In
                // Customize the header is where a drag starts, so it's off.
                TapHandler {
                    enabled: !frame.editing
                    onLongPressed: {
                        const at = header.mapToItem(frame, point.position.x, point.position.y)
                        frame.openMenu(at.x, at.y, false)
                    }
                }
            }

            // Edit mode: the card's sizes and Hide (none for a card with one size
            // that can't be hidden, such as the call).
            Item {
                id: editRow
                width: parent.width
                // Room under the sizes: the phone's picture reaches past its own
                // row. On every card, so cards side by side still line up.
                readonly property real below: 8
                height: visible ? Math.max(sizes.height, hideButton.height) + below : 0
                // Not on a card with nothing to show: its sizes are in its menu,
                // and it stays one line while arranging.
                visible: frame.editing && !frame.resting
                         && ((frame.spec.sizes !== undefined && frame.spec.sizes.length > 1) || frame.spec.hideable === true)
                Row {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.verticalCenterOffset: -editRow.below / 2
                    spacing: 8
                    opacity: frame.fitted
                    Segmented {
                        id: sizes
                        objectName: "cardSizes"
                        anchors.verticalCenter: parent.verticalCenter
                        visible: frame.spec.sizes !== undefined && frame.spec.sizes.length > 1
                        options: (frame.spec.sizes || []).map(s => ({
                            value: s,
                            label: s === "s" ? qsTr("S", "card size") : s === "l" ? qsTr("L", "card size") : qsTr("M", "card size")
                        }))
                        value: frame.size
                        onPicked: (v) => frame.controller.setSize(frame.cardId, v)
                        Accessible.name: qsTr("Size")
                    }
                }
                Button {
                    id: hideButton
                    objectName: "cardHide"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.verticalCenterOffset: -editRow.below / 2
                    visible: frame.spec.hideable === true
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.eyeOff
                    text: qsTr("Hide")
                    Accessible.name: qsTr("Hide %1").arg(frame.title)
                    onClicked: frame.controller.hide(frame.cardId)
                }
            }

            Item {
                id: body
                objectName: "cardBody"
                width: parent.width
                height: childrenRect.height
            }
        }
    }

    // Edit mode: the content shows as it is and takes no input; a press on
    // it starts a drag.
    MouseArea {
        id: bodyMover
        z: 5
        x: column.x
        y: column.y + body.y
        width: body.width
        height: body.height
        visible: frame.editing
        hoverEnabled: true
        preventStealing: true
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        cursorShape: frame.dragging ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onPressed: (mouse) => {
            if (mouse.button === Qt.LeftButton)
                frame.pointerPressed(bodyMover, mouse)
            else
                frame.forceActiveFocus(Qt.MouseFocusReason)
        }
        // It hovers for the cursor: only a held button moves the card.
        onPositionChanged: (mouse) => {
            if (bodyMover.pressed)
                frame.pointerMoved(bodyMover, mouse)
        }
        onReleased: frame.pointerReleased(true)
        onCanceled: frame.pointerReleased(false)
        onWheel: (wheel) => wheel.accepted = false
    }

    // A resize strip: `edges` says which edges it moves.
    component Handle: MouseArea {
        property var edges: ({})
        preventStealing: true
        acceptedButtons: Qt.LeftButton
        Accessible.ignored: true
        onPressed: (mouse) => frame.resizePressed(mapToItem(null, mouse.x, mouse.y), edges)
        onPositionChanged: (mouse) => frame.resizeMoved(mapToItem(null, mouse.x, mouse.y))
        onReleased: frame.pointerReleased(true)
        onCanceled: frame.pointerReleased(false)
    }

    // Edit mode: the edges resize. The sides take columns, the bottom steps
    // the size, the corner does both. Each strip reaches half its width into
    // the gutter, so it's easy to hit and never meets the next card's.
    Item {
        id: handles
        anchors.fill: parent
        z: 7
        visible: frame.editing && frame.homeGrid !== null && !frame.picked
        opacity: frame.fitted
        readonly property bool sides: frame.homeGrid !== null && !frame.homeGrid.stacked
        readonly property bool sized: frame.spec.sizes !== undefined && frame.spec.sizes.length > 1

        Handle {
            objectName: "resizeLeft"
            visible: handles.sides
            edges: ({ left: true, right: false, bottom: false })
            x: -6
            y: 12
            width: 12
            height: Math.max(0, parent.height - 24)
            cursorShape: Qt.SizeHorCursor
        }
        Handle {
            objectName: "resizeRight"
            visible: handles.sides
            edges: ({ left: false, right: true, bottom: false })
            x: parent.width - 6
            y: 12
            width: 12
            height: Math.max(0, parent.height - 36)
            cursorShape: Qt.SizeHorCursor
        }
        Handle {
            objectName: "resizeBottom"
            visible: handles.sized
            edges: ({ left: false, right: false, bottom: true })
            x: 12
            y: parent.height - 6
            width: Math.max(0, parent.width - 36)
            height: 12
            cursorShape: Qt.SizeVerCursor
        }
        Handle {
            id: corner
            objectName: "resizeCorner"
            visible: handles.sides || handles.sized
            edges: ({ left: false, right: handles.sides, bottom: handles.sized })
            x: parent.width - 20
            y: parent.height - 20
            width: 24
            height: 24
            cursorShape: handles.sides && handles.sized ? Qt.SizeFDiagCursor
                       : handles.sides ? Qt.SizeHorCursor : Qt.SizeVerCursor
            // A small grip: two short strokes across the corner.
            Rectangle {
                x: 7
                y: 11
                width: 12
                height: 1.5
                radius: 1
                rotation: -45
                antialiasing: true
                color: frame.held ? Theme.primary : Theme.outline
            }
            Rectangle {
                x: 11
                y: 14
                width: 6
                height: 1.5
                radius: 1
                rotation: -45
                antialiasing: true
                color: frame.held ? Theme.primary : Theme.outline
            }
        }
    }

    HoverHandler { id: hover }
}
