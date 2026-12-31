// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// One phone notification in the feed: app, title and text, its actions,
// an inline reply when the app offers one, and dismiss and options buttons
// (what this app's notifications do on this PC).
Item {
    id: item
    required property string deviceId
    required property string deviceName
    required property string key
    required property string app
    required property string appName
    required property string title
    required property string text
    required property string sub
    required property real when
    required property string iconUrl
    required property string imageId
    required property string actions
    required property string replyAction
    required property string replyLabel
    required property string replies
    required property string otpCode
    required property string live
    // The phone won't dismiss it (ongoing or no-clear), so it has no Dismiss.
    required property bool ongoing
    required property int groupCount
    required property int groupIndex
    required property bool groupExpanded
    required property string groupSummary
    // Bumped by the feed every minute, so relative times stay right.
    property int clock: 0
    property int chronoTick: 0
    property bool showDeviceName: false
    property bool listNavigation: false

    readonly property bool isGrouped: groupCount > 1
    readonly property bool isGroupLead: isGrouped && groupIndex === 0
    readonly property bool isGroupChild: isGrouped && groupIndex > 0
    readonly property bool canDismiss: !ongoing || (isGroupLead && !groupExpanded && groupCount > 1)
    readonly property bool canCopyText: title.length > 0 || text.length > 0
    readonly property var buttons: { try { return JSON.parse(actions) } catch (e) { return [] } }
    readonly property var sent: { try { return JSON.parse(replies) } catch (e) { return [] } }
    readonly property var liveData: {
        if (!live || live.length === 0)
            return null
        try {
            return JSON.parse(live)
        } catch (e) {
            return null
        }
    }
    readonly property bool isLive: liveData !== null
    readonly property bool hasProgress: isLive && (Boolean(liveData.indeterminate) || Number(liveData.max) > 0)
    readonly property var liveSegments: isLive && liveData.segments ? liveData.segments : []
    readonly property var livePoints: isLive && liveData.points ? liveData.points : []
    readonly property string liveBadgeText: {
        if (!isLive)
            return ""
        const c = (liveData.chip || "").trim()
        return c.length > 0 ? c : qsTr("LIVE")
    }
    readonly property string liveRightLabel: {
        if (!isLive)
            return ""
        if (liveData.chronometer)
            return chronoText()
        if (!liveData.indeterminate && Number(liveData.max) > 0) {
            const pct = Math.min(100, Math.max(0, Math.round(Number(liveData.progress) * 100 / Number(liveData.max))))
            return Format.percent(pct)
        }
        return ""
    }
    property bool replying: false
    property alias replyText: input.text
    // Whom the reply was started for: an app can show another chat in the same
    // notification while it's being written.
    property string replyTitle: ""
    property bool replyChanged: false
    onTitleChanged: if (replying && title !== replyTitle) replyChanged = true
    property bool canOpenApp: false
    // A text or call the app shows itself (Messages, Calls) when that's turned
    // on: clickable even where the phone's app can't open in a window.
    readonly property bool opensHere: Preferences.openNotificationsInApp && AppController.capsRevision >= 0
        && NotificationList.canOpenInApp(item.deviceId, item.key)
    readonly property bool clickable: item.canOpenApp || item.opensHere
    signal optionsRequested
    signal openAppRequested
    signal imageClicked(string image)
    signal navigateRequested(int delta)
    signal dismissedByKey

    // How its list shows a row go: called with the row and what takes it out
    // (Glides.leave). Without one, it's simply taken out.
    property var leaves: null
    function dismissSelf() {
        if (!canDismiss)
            return
        const device = item.deviceId, key = item.key
        const group = isGroupLead && !groupExpanded ? item.app : ""
        const out = () => {
            if (group.length > 0)
                NotificationList.dismissGroup(device, group)
            else
                NotificationList.dismiss(device, key)
        }
        // The rest of a group goes; the newest, which can't, stays.
        if (leaves && !(group.length > 0 && ongoing))
            leaves(item, out)
        else
            out()
    }

    implicitHeight: content.implicitHeight + 24
    height: implicitHeight
    activeFocusOnTab: true
    Accessible.role: item.clickable ? Accessible.Button : Accessible.ListItem
    Accessible.name: [
        item.appName,
        item.showDeviceName ? item.deviceName : "",
        item.title,
        item.text
    ].filter(s => s.length > 0).join(", ")
    Accessible.description: item.opensHere ? qsTr("Open %1 here").arg(item.appName)
        : item.canOpenApp ? qsTr("Open %1 in an app window").arg(item.appName) : ""
    Accessible.onPressAction: if (item.clickable && !item.replying) item.openApp()
    Keys.onPressed: (event) => {
        if (item.replying)
            return
        if (event.key === Qt.Key_Delete && item.canDismiss) {
            item.dismissedByKey()
            item.dismissSelf()
            event.accepted = true
            return
        }
        if (item.listNavigation && event.key === Qt.Key_Down) {
            item.navigateRequested(1)
            event.accepted = true
            return
        }
        if (item.listNavigation && event.key === Qt.Key_Up) {
            item.navigateRequested(-1)
            event.accepted = true
            return
        }
        if (item.clickable
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
            item.openApp()
            event.accepted = true
        }
    }

    readonly property bool windowVisible: Window.window
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized

    // Ticks once per second only for visible chronometer notifications while the window is shown.
    Timer {
        id: chronoTimer
        interval: 1000
        repeat: true
        running: item.isLive && Boolean(item.liveData.chronometer)
                 && item.visible && item.windowVisible
        onTriggered: item.chronoTick++
    }

    function chronoText() {
        if (!isLive || !liveData.chronometer)
            return ""
        chronoTick
        const target = Number(liveData.when || when)
        const diffMs = liveData.countdown
            ? Math.max(0, target - Date.now())
            : Math.max(0, Date.now() - target)
        const totalSecs = Math.floor(diffMs / 1000)
        const hrs = Math.floor(totalSecs / 3600)
        const mins = Math.floor((totalSecs % 3600) / 60)
        const secs = totalSecs % 60
        const pad = (n) => (n < 10 ? "0" + n : String(n))
        if (hrs > 0)
            return hrs + ":" + pad(mins) + ":" + pad(secs)
        return mins + ":" + pad(secs)
    }

    function segmentFillFraction(index) {
        if (!isLive || liveSegments.length === 0)
            return 0
        const prog = Number(liveData.progress || 0)
        let start = 0
        for (let i = 0; i < index; i++)
            start += Number(liveSegments[i].length || 0)
        const len = Math.max(1, Number(liveSegments[index].length || 1))
        return Math.min(1, Math.max(0, (prog - start) / len))
    }

    function timeText() {
        clock // re-evaluated each minute
        const minutes = Math.round((Date.now() - when) / 60000)
        if (minutes < 1) return qsTr("now")
        if (minutes < 60) return qsTr("%n min", "", minutes)
        const date = new Date(when)
        if (Date.now() - when < 24 * 3600 * 1000) return date.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
        return date.toLocaleDateString(Qt.locale(), Locale.ShortFormat)
    }

    // Opened here: the Notifications badge stops counting it (#1104). A text
    // or call opens in Messages or Calls when that's turned on, else the app.
    function openApp() {
        NotificationList.markSeen(item.deviceId, item.key)
        if (!NotificationList.openInApp(item.deviceId, item.key) && item.canOpenApp)
            item.openAppRequested()
    }

    function send() {
        if (input.text.trim().length === 0)
            return
        if (item.replyChanged && item.title !== item.replyTitle) {
            // Held once, with the line below saying why.
            item.replyTitle = item.title
            return
        }
        NotificationList.reply(item.deviceId, item.key, item.replyAction, input.text)
        input.text = ""
        item.endReply()
    }
    // The reply's box takes the place of the buttons, and gives it back.
    function startReply() {
        item.replyTitle = item.title
        item.replyChanged = false
        item.replying = true
        input.forceActiveFocus()
        boxTurn.come(0, Theme.rowTravel)
    }
    // With what was already written in it.
    function focusReply() {
        if (item.replying)
            input.forceActiveFocus()
        else if (item.replyAction.length > 0)
            item.startReply()
    }
    function endReply() {
        item.replying = false
        item.replyChanged = false
        buttonsTurn.come(0, 0)
    }

    // Hover tracking; clicking the card body opens the app window when available.
    MouseArea {
        id: hover
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: item.clickable && !item.replying ? Qt.LeftButton : Qt.NoButton
        cursorShape: item.clickable && !item.replying ? Theme.controlCursor : Qt.ArrowCursor
        onClicked: if (item.clickable && !item.replying) item.openApp()
    }

    // Stacked card visual depth behind collapsed notification groups.
    Rectangle {
        visible: item.isGroupLead && !item.groupExpanded && item.groupCount > 2
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        anchors.bottomMargin: -5
        height: 10
        radius: Theme.radiusMd
        color: Theme.surfaceContainer
        border.width: 1
        border.color: Theme.outlineVariant
        opacity: 0.45
    }
    Rectangle {
        visible: item.isGroupLead && !item.groupExpanded
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        anchors.bottomMargin: -2
        height: 8
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.outlineVariant
        opacity: 0.65
    }

    // A calm highlighted container for Live Updates.
    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        visible: item.isLive
        color: Theme.graphite
            ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.03)
            : Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b,
                      Theme.dark ? 0.24 : 0.36)
        border.width: item.isLive ? 1 : 0
        border.color: Theme.graphite
            ? Theme.outlineVariant
            : Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.34 : 0.24)
    }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: "transparent"
        border.width: Theme.focusVisible(item) ? 2 : 0
        border.color: Theme.primary
        visible: Theme.focusVisible(item)
    }

    // Subtle vertical thread bar connecting expanded notifications in the same app group.
    Rectangle {
        visible: item.isGroupChild
        anchors.left: parent.left
        anchors.leftMargin: 27
        y: 0
        width: 2
        height: parent.height
        radius: 1
        color: Theme.outlineVariant
        opacity: 0.45
    }

    // App icon, or its initial when the phone didn't send one.
    Item {
        id: icon
        anchors.left: parent.left
        anchors.leftMargin: item.isGroupChild ? 20 : 12
        y: 12
        width: item.isGroupChild ? 24 : 32; height: item.isGroupChild ? 24 : 32
        Image {
            id: image
            anchors.fill: parent
            source: item.iconUrl
            sourceSize: Qt.size(64, 64)
            // A small file of the app's own: read at once for a window that
            // isn't on screen yet, so no initial shows in its place.
            asynchronous: !Theme.opening
            smooth: true
            mipmap: true
            visible: status === Image.Ready
        }
        Avatar {
            anchors.fill: parent
            visible: image.status !== Image.Ready
            name: item.appName
        }
    }

    Column {
        id: content
        anchors.left: icon.right
        anchors.leftMargin: 12
        anchors.right: parent.right
        anchors.rightMargin: topActions.width + 16
        y: 12
        spacing: 4

        Item {
            width: parent.width
            height: Math.max(metaRow.height, liveReadout.height)

            Row {
                id: metaRow
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6

                // Live chip pill (shortCriticalText or "LIVE").
                Rectangle {
                    id: livePill
                    visible: item.isLive
                    anchors.verticalCenter: parent.verticalCenter
                    height: 18
                    width: livePillRow.width + 12
                    radius: Theme.graphite ? Theme.radiusSm : 9
                    color: Theme.graphite ? "transparent" : Theme.primaryContainer
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.primary

                    Row {
                        id: livePillRow
                        anchors.centerIn: parent
                        spacing: 4
                        Rectangle {
                            width: 5
                            height: 5
                            radius: 2.5
                            anchors.verticalCenter: parent.verticalCenter
                            color: Theme.graphite ? Theme.primary : Theme.primaryContainerContent
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "body"
                            font.features: ({ "tnum": 1 })
                            size: 10
                            weight: Font.Bold
                            color: Theme.graphite ? Theme.primary : Theme.primaryContainerContent
                            text: item.liveBadgeText
                        }
                    }
                }

                // Calm count badge for grouped app notifications.
                Rectangle {
                    id: groupCountBadge
                    visible: item.isGroupLead
                    anchors.verticalCenter: parent.verticalCenter
                    height: 18
                    width: groupCountLabel.width + 12
                    radius: Theme.graphite ? Theme.radiusSm : 9
                    color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                    border.width: Theme.graphite ? 1 : 0
                    border.color: Theme.outlineVariant
                    Txt {
                        id: groupCountLabel
                        anchors.centerIn: parent
                        role: "body"
                        font.features: ({ "tnum": 1 })
                        size: 10
                        weight: Font.DemiBold
                        color: Theme.surfaceContentVariant
                        text: String(item.groupCount)
                    }
                }

                Txt {
                    id: metaLabel
                    objectName: "metaLabel"
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.max(40, content.width - (livePill.visible ? livePill.width + 6 : 0)
                                        - (groupCountBadge.visible ? groupCountBadge.width + 6 : 0)
                                        - (liveReadout.visible ? liveReadout.width + 8 : 0))
                    role: "caption"
                    muted: true
                    elide: Text.ElideRight
                    text: (item.isLive
                           ? [item.appName, item.showDeviceName ? item.deviceName : "", item.sub]
                           : [item.appName, item.showDeviceName ? item.deviceName : "", item.sub, item.timeText()]).filter(s => s.length > 0).join(" · ")
                }
            }

            Txt {
                id: liveReadout
                visible: item.liveRightLabel.length > 0
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                role: "body"
                font.features: ({ "tnum": 1 })
                size: 11
                weight: Font.DemiBold
                color: Theme.primary
                text: item.liveRightLabel
            }
        }
        Txt {
            width: parent.width
            visible: item.title.length > 0
            role: "title"
            size: 14
            text: item.title
        }
        Txt {
            width: parent.width
            visible: item.text.length > 0
            role: "body"
            text: item.text
            wrapMode: Text.Wrap
            maximumLineCount: 4
        }

        // Live progress bar (smooth, indeterminate, or multi-segment with milestone points).
        Item {
            id: liveBarBox
            // Progress isn't mirrored in a right-to-left language: its segments
            // and milestone points all run left to right.
            LayoutMirroring.enabled: false
            LayoutMirroring.childrenInherit: true
            width: parent.width
            height: 12
            visible: item.hasProgress

            // Smooth single-track bar when no segments are defined.
            Rectangle {
                id: smoothTrack
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: 6
                radius: 3
                visible: item.liveSegments.length === 0
                color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b,
                               Theme.dark ? 0.16 : 0.12)

                Rectangle {
                    height: parent.height
                    radius: 3
                    x: item.isLive && item.liveData.indeterminate ? Math.round(parent.width * 0.15) : 0
                    width: {
                        if (!item.isLive)
                            return 0
                        if (item.liveData.indeterminate)
                            return Math.max(24, Math.round(parent.width * 0.35))
                        const maxVal = Math.max(1, Number(item.liveData.max || 1))
                        const ratio = Math.min(1, Math.max(0, Number(item.liveData.progress || 0) / maxVal))
                        return ratio > 0 ? Math.max(6, Math.round(parent.width * ratio)) : 0
                    }
                    color: Theme.primary
                    Behavior on width {
                        enabled: !Theme.reduceMotion
                        NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                    }
                }
            }

            // Multi-segment progress bar (Android 16 ProgressStyle.Segment).
            Row {
                id: segRow
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: 6
                spacing: 3
                visible: item.liveSegments.length > 0
                readonly property real totalLen: {
                    let s = 0
                    for (let i = 0; i < item.liveSegments.length; i++)
                        s += Math.max(1, Number(item.liveSegments[i].length || 1))
                    return Math.max(1, s)
                }
                readonly property real availW: Math.max(10, width - spacing * Math.max(0, item.liveSegments.length - 1))

                Repeater {
                    model: item.liveSegments
                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        height: 6
                        radius: 3
                        width: Math.max(6, Math.floor(segRow.availW * Math.max(1, Number(modelData.length || 1)) / segRow.totalLen))
                        color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b,
                                       Theme.dark ? 0.16 : 0.12)

                        Rectangle {
                            height: parent.height
                            radius: 3
                            width: Math.round(parent.width * item.segmentFillFraction(index))
                            color: modelData.color && modelData.color.length > 0 ? modelData.color : Theme.primary
                            Behavior on width {
                                enabled: !Theme.reduceMotion
                                NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                            }
                        }
                    }
                }
            }

            // Milestone points (Android 16 ProgressStyle.Point).
            Repeater {
                model: item.livePoints
                delegate: Rectangle {
                    required property var modelData
                    readonly property real maxVal: Math.max(1, Number(item.isLive ? item.liveData.max : 1))
                    readonly property real posRatio: Math.min(1, Math.max(0, Number(modelData.position || 0) / maxVal))
                    readonly property bool reached: item.isLive && Number(item.liveData.progress || 0) >= Number(modelData.position || 0)
                    width: 8
                    height: 8
                    radius: 4
                    anchors.verticalCenter: parent.verticalCenter
                    x: Math.round((liveBarBox.width - width) * posRatio)
                    color: reached
                        ? (modelData.color && modelData.color.length > 0 ? modelData.color : Theme.primary)
                        : Theme.surfaceContainerHighest
                    border.width: 1.5
                    border.color: modelData.color && modelData.color.length > 0 ? modelData.color : Theme.primary
                }
            }
        }

        // The picture it shows (a photo in a message), up to a modest size. Its
        // room is there before it has loaded, so nothing below it moves.
        RoundedImage {
            id: picture
            objectName: "notificationPicture"
            width: Math.min(parent.width, 320)
            readonly property real shape: status === Image.Ready
                ? implicitImageHeight / Math.max(1, implicitImageWidth)
                : status === Image.Loading ? NotificationList.pictureShape(item.imageId) : 0
            height: Math.min(220, width * shape)
            visible: item.imageId.length > 0 && shape > 0
            source: item.imageId.length > 0 ? NotificationList.picture(item.imageId) : ""
            sourceSize.width: 640
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Open the picture")
            Accessible.onPressAction: item.imageClicked(item.imageId)
            Keys.onPressed: (event) => {
                if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                    return
                event.accepted = true
                if (!event.isAutoRepeat)
                    item.imageClicked(item.imageId)
            }
            FocusRing {}
            HoverHandler { cursorShape: Theme.controlCursor }
            TapHandler {
                onTapped: {
                    if (item.imageId.length > 0)
                        item.imageClicked(item.imageId)
                }
            }
        }

        // Replies sent from this PC.
        Repeater {
            model: item.sent
            delegate: Row {
                id: sentReply
                required property var modelData
                readonly property string problem: modelData.problem || ""
                width: content.width
                spacing: 6
                opacity: modelData.pending ? 0.55 : 1
                Behavior on opacity { NumberAnimation { duration: Theme.fadeNormal } }
                Icon {
                    size: 16
                    anchors.verticalCenter: parent.verticalCenter
                    name: sentReply.problem.length > 0 ? Icons.warning : modelData.pending ? Icons.send : Icons.check
                    color: sentReply.problem.length > 0 ? Theme.error : Theme.primary
                }
                Txt {
                    objectName: "sentReply"
                    width: parent.width - 22
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    // What wasn't sent is to be read whole.
                    maximumLineCount: sentReply.problem.length > 0 ? 100 : 3
                    text: sentReply.problem === "failed" ? qsTranslate("MessagesPage", "Not sent") + " · " + modelData.text
                        : sentReply.problem === "unsure" ? qsTranslate("MessagesPage", "May not have gone out. Check on the phone.") + "\n" + modelData.text
                        : modelData.pending ? qsTr("Sending: %1").arg(modelData.text) : qsTr("You: %1").arg(modelData.text)
                }
            }
        }

        Flow {
            id: buttonsRow
            Glide { id: buttonsTurn; item: buttonsRow }
            // Alone, a text button's padding doesn't show: its words start in
            // line with the text above.
            readonly property bool wordsFirst: item.otpCode.length === 0 && item.replyAction.length === 0
            x: !wordsFirst ? 0 : (LayoutMirroring.enabled ? 10 : -10)
            width: parent.width
            spacing: 6
            topPadding: 4
            visible: !item.replying && (item.otpCode.length > 0 || item.replyAction.length > 0 || item.buttons.length > 0)
            Button {
                visible: item.otpCode.length > 0
                variant: "tonal"
                size: "sm"
                iconPath: Icons.copy
                text: qsTr("Copy code")
                onClicked: NotificationList.copyCode(item.otpCode)
            }
            Button {
                objectName: "replyButton"
                visible: item.replyAction.length > 0
                variant: "tonal"
                size: "sm"
                text: item.replyLabel.length > 0 ? item.replyLabel : qsTr("Reply")
                onClicked: item.startReply()
            }
            Repeater {
                model: item.buttons
                delegate: Button {
                    required property var modelData
                    variant: "text"
                    size: "sm"
                    text: modelData.title
                    onClicked: NotificationList.runAction(item.deviceId, item.key, modelData.id)
                }
            }
        }

        // Inline reply.
        Rectangle {
            id: replyBox
            Glide { id: boxTurn; item: replyBox }
            width: parent.width
            height: 40
            visible: item.replying
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: input.activeFocus ? 2 : 1
            border.color: input.activeFocus ? Theme.primary : Theme.outlineVariant

            Field {
                id: input
                objectName: "replyInput"
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.right: sendButton.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                Keys.onReturnPressed: item.send()
                Keys.onEnterPressed: item.send()
                Keys.onEscapePressed: { text = ""; item.endReply() }
                Accessible.name: qsTr("Reply to %1").arg(item.title)

                hint: qsTr("Reply to %1").arg(item.title.length > 0 ? item.title : item.appName)
            }
            IconButton {
                id: sendButton
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.send
                label: qsTr("Send")
                enabled: input.text.trim().length > 0
                onClicked: item.send()
            }
        }

        Txt {
            objectName: "replyChangedLabel"
            width: parent.width
            visible: item.replying && item.replyChanged
            role: "label"
            muted: true
            wrapMode: Text.Wrap
            text: qsTr("This notification changed. Your reply goes to %1 now.")
                .arg(item.title.length > 0 ? item.title : item.appName)
        }

        // Collapsible group bar for apps with 2+ notifications.
        Row {
            id: groupBar
            Glide { item: groupBar }
            visible: item.isGroupLead
            width: parent.width
            spacing: 8
            topPadding: 2

            Button {
                id: toggleGroupBtn
                objectName: "toggleGroupButton"
                variant: "tonal"
                size: "sm"
                iconPath: item.groupExpanded ? Icons.chevronUp : Icons.chevronDown
                text: item.groupExpanded
                      ? qsTr("Show less")
                      : qsTr("+%n more", "", item.groupCount - 1)
                onClicked: NotificationList.toggleGroup(item.app)
            }

            Button {
                id: clearGroupBtn
                objectName: "clearGroupButton"
                variant: "text"
                size: "sm"
                iconPath: Icons.close
                text: qsTr("Clear %1").arg(item.groupCount)
                onClicked: NotificationList.dismissGroup(item.deviceId, item.app)
            }
        }
    }

    Row {
        id: topActions
        anchors.right: parent.right
        anchors.rightMargin: 8
        y: 8
        spacing: 0

        IconButton {
            id: copyBtn
            objectName: "copyButton"
            iconPath: Icons.copy
            visible: item.canCopyText
            label: qsTr("Copy text")
            opacity: hover.containsMouse || activeFocus || item.activeFocus ? 1 : 0.55
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
            onClicked: NotificationList.copyText(item.title, item.text)
        }
        IconButton {
            id: optionsBtn
            objectName: "optionsButton"
            iconPath: Icons.more
            label: qsTr("Options for %1").arg(item.appName)
            // Like Dismiss: always there (for keyboards and screen readers),
            // quiet until hovered.
            opacity: hover.containsMouse || activeFocus || item.activeFocus ? 1 : 0.55
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
            onClicked: item.optionsRequested()
        }
        IconButton {
            id: dismiss
            objectName: "dismissButton"
            iconPath: Icons.close
            visible: item.canDismiss
            label: item.isGroupLead && !item.groupExpanded
                   ? qsTr("Dismiss %n notifications from %1", "", item.groupCount).arg(item.appName)
                   : qsTr("Dismiss")
            // Always there (for keyboards and screen readers), quiet until hovered.
            opacity: hover.containsMouse || activeFocus || item.activeFocus ? 1 : 0.55
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
            onClicked: item.dismissSelf()
        }
    }
}
