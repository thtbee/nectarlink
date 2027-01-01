// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The sheet to add or edit a Deck tile: what it can do on the left, in groups,
// and the chosen action's own fields on the right. Each side scrolls by
// itself, and Save stays in sight.
Sheet {
    id: editorSheet
    required property Item page
    required property FilePicker imagePicker
    required property FilePicker appFilePicker

    cardWidth: 780

    // Delete was pressed once: the next press deletes.
    property bool confirmDelete: false
    onOpenedChanged: confirmDelete = false

    property string tileId: ""
    property string actionKind: "shortcut"
    property string tileLabel: ""
    property bool labelCustomized: false
    property string tileIcon: "keyboard"
    property string tileColor: "amber"
    property string paramValue: ""
    property bool modCtrl: false
    property bool modAlt: false
    property bool modShift: false
    property bool modWin: false
    property string errorText: ""
    // The ID and file: URL of the tile's picture, shown instead of its
    // icon, or "" (#490); choosingImage while a chosen file is prepared.
    property string tileImage: ""
    property string tileImageUrl: ""
    property bool choosingImage: false
    // A macro's steps while it's edited; saved as JSON in paramValue (#490).
    // An on/off tile's two actions too (#640): always two places, on then
    // off, null until chosen.
    property var macroSteps: []
    readonly property bool isToggle: actionKind === "toggle"
    // The on/off place to fill next, or -1 when both are chosen.
    readonly property int toggleGap: !isToggle ? -1 : (!macroSteps[0] ? 0 : (!macroSteps[1] ? 1 : -1))

    function setSteps(steps) { macroSteps = steps; paramValue = JSON.stringify(steps) }
    function addStep(kind) {
        const step = { kind: kind, param: kind === "shortcut" ? "c" : kind === "open_url" ? "https://" : "",
                       ctrl: kind === "shortcut", alt: false, shift: false, win: false, delay: 0 }
        const steps = macroSteps.slice()
        if (isToggle) {
            while (steps.length < 2) steps.push(null)
            steps[toggleGap] = step
        } else {
            steps.push(step)
        }
        setSteps(steps)
    }
    // A step's box, as it's typed in: changed in place, because new steps
    // rebuild the rows and the box with them.
    function typeStep(i, field, value) {
        macroSteps[i][field] = value
        paramValue = JSON.stringify(macroSteps)
    }
    function changeStep(i, field, value) {
        const steps = macroSteps.slice()
        const s = Object.assign({}, steps[i])
        s[field] = value
        steps[i] = s
        setSteps(steps)
    }
    function moveStep(i, by) {
        const j = i + by
        if (j < 0 || j >= macroSteps.length) return
        const steps = macroSteps.slice()
        const s = steps[i]
        steps[i] = steps[j]
        steps[j] = s
        setSteps(steps)
    }
    function removeStep(i) {
        const steps = macroSteps.slice()
        if (isToggle)
            steps[i] = null
        else
            steps.splice(i, 1)
        setSteps(steps)
    }

    function selectKind(kind) {
        // Another kind of action: the last one's value and keys don't carry over.
        if (kind !== actionKind) {
            paramValue = ""
            macroSteps = []
            modCtrl = false
            modAlt = false
            modShift = false
            modWin = false
        }
        actionKind = kind
        if (!labelCustomized || tileLabel.trim().length === 0) {
            tileLabel = page.defaultName(kind)
        }
        tileIcon = DeckController.defaultIconFor(kind)
        tileColor = DeckController.defaultColorFor(kind)
        errorText = ""
        if (kind === "shortcut" && paramValue.length === 0) {
            paramValue = "c"
            modCtrl = true
        } else if (kind === "open_url" && paramValue.length === 0) {
            paramValue = "https://"
        }
        if (kind === "macro")
            setSteps(macroSteps)
        else if (kind === "toggle")
            setSteps(macroSteps.length === 2 ? macroSteps : [null, null])
    }

    // The groups of phone apps to pick one from, for a tile or a step (#1085).
    component GroupPicker: Column {
        id: groupPicker
        required property var groups
        property string chosen: ""
        signal picked(var group)
        spacing: 6
        Flow {
            width: parent.width
            spacing: 6
            visible: groupPicker.groups.length > 0
            Repeater {
                model: groupPicker.groups
                delegate: Chip {
                    required property var modelData
                    objectName: "deckAppGroup_" + modelData.id
                    interactive: true
                    selected: groupPicker.chosen === modelData.id
                    verbatim: true
                    text: modelData.name
                    Accessible.role: Accessible.RadioButton
                    Accessible.checked: selected
                    onClicked: groupPicker.picked(modelData)
                }
            }
        }
        Txt {
            objectName: "deckNoGroups"
            width: parent.width
            visible: groupPicker.groups.length === 0
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
            role: "bodySmall"
            muted: true
            text: qsTranslate("DeckPage", "No app groups yet. Make one on the Apps page: More › New app group.")
        }
    }

    Column {
        width: parent.width
        spacing: 10

        // Sheet Header + Live Tile Preview
        Row {
            width: parent.width
            spacing: 14

            Column {
                width: parent.width - previewBox.width - 14
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4
                Txt {
                    text: editorSheet.tileId.length === 0 ? qsTranslate("DeckPage", "Add tile") : qsTranslate("DeckPage", "Edit tile")
                    role: "headline"
                }
                Txt {
                    width: parent.width
                    visible: page.onMac
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    text: page.macNote
                }
            }

            // Live miniature tile preview
            Rectangle {
                id: previewBox
                width: 148; height: 68
                radius: Theme.radiusMd
                color: Theme.graphite ? "transparent" : Theme.tileColor
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.outlineVariant

                DeckBadge {
                    anchors.left: parent.left
                    anchors.leftMargin: 10
                    y: 10
                    width: 24; height: 24
                    color: Theme.graphite ? Theme.surfaceContainerHigh : Theme.secondaryContainer
                    imageUrl: editorSheet.tileImageUrl
                    iconSize: Theme.iconXs
                    iconPath: page.iconPathFor(editorSheet.tileIcon, editorSheet.actionKind)
                    iconColor: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                }
                Txt {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.margins: 10
                    text: editorSheet.tileLabel.length > 0 ? editorSheet.tileLabel : page.defaultName(editorSheet.actionKind)
                    role: "bodySmall"
                    weight: Font.DemiBold
                    elide: Text.ElideRight
                    color: Theme.surfaceContent
                }
            }
        }

        Divider { width: parent.width }

        Item {
            width: parent.width
            // What the window has room for, beside the header and the footer.
            height: Math.max(200, Math.min(500, editorSheet.height - 48 - 24 - 72 - 68 - 44))

            // ---- What it does ----
            ScrollRail { flick: kindFlick }
            Flickable {
                id: kindFlick
                objectName: "deckKinds"
                anchors.left: parent.left
                width: 212
                height: parent.height
                contentHeight: kindColumn.height
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                Column {
                    id: kindColumn
                    width: kindFlick.width - 12
                    spacing: 2
                    Accessible.role: Accessible.List
                    Accessible.name: qsTranslate("DeckPage", "Action")
                    Repeater {
                        model: page.actionGroups
                        delegate: Column {
                            id: kindGroup
                            required property var modelData
                            required property int index
                            width: kindColumn.width
                            spacing: 2
                            Txt {
                                width: parent.width
                                topPadding: kindGroup.index === 0 ? 0 : 10
                                bottomPadding: 4
                                leftPadding: 10
                                role: "label"
                                muted: true
                                text: kindGroup.modelData.title
                                Accessible.role: Accessible.Heading
                            }
                            Repeater {
                                model: kindGroup.modelData.choices
                                delegate: Rectangle {
                                    id: kindRow
                                    required property var modelData
                                    readonly property bool chosen: editorSheet.actionKind === modelData.id
                                    objectName: "deckKind_" + modelData.id
                                    width: kindGroup.width
                                    height: Math.max(34, kindName.implicitHeight + 14)
                                    radius: Theme.radiusSm
                                    activeFocusOnTab: true
                                    color: chosen ? (Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer)
                                        : kindHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                                        : "transparent"
                                    border.width: Theme.focusVisible(kindRow) ? 2 : 0
                                    border.color: Theme.primary
                                    Accessible.role: Accessible.RadioButton
                                    Accessible.name: modelData.label
                                    Accessible.checked: chosen
                                    Accessible.onPressAction: editorSheet.selectKind(modelData.id)
                                    Keys.onPressed: (event) => {
                                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                            editorSheet.selectKind(modelData.id)
                                            event.accepted = true
                                        }
                                    }
                                    Icon {
                                        id: kindIcon
                                        anchors.left: parent.left
                                        anchors.leftMargin: 10
                                        anchors.verticalCenter: parent.verticalCenter
                                        size: Theme.iconSm
                                        name: page.iconPathFor(DeckController.defaultIconFor(kindRow.modelData.id), "")
                                        color: kindName.color
                                    }
                                    Txt {
                                        id: kindName
                                        anchors.left: kindIcon.right
                                        anchors.leftMargin: 10
                                        anchors.right: parent.right
                                        anchors.rightMargin: 8
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "bodySmall"
                                        wrapMode: Text.WordWrap
                                        elide: Text.ElideNone
                                        color: kindRow.chosen ? (Theme.graphite ? Theme.surface : Theme.secondaryContainerContent) : Theme.surfaceContent
                                        Accessible.ignored: true
                                        text: kindRow.modelData.label
                                    }
                                    HoverHandler { id: kindHover; cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: editorSheet.selectKind(kindRow.modelData.id) }
                                }
                            }
                        }
                    }
                }
            }
            Rectangle {
                id: kindLine
                anchors.left: kindFlick.right
                width: 1
                height: parent.height
                color: Theme.outlineVariant
            }

            // ---- The chosen action's own fields ----
            ScrollRail { flick: fieldsFlick }
            Flickable {
                id: fieldsFlick
                anchors.left: kindLine.right
                anchors.leftMargin: 16
                anchors.right: parent.right
                height: parent.height
                contentHeight: fieldsColumn.height + 4
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                Column {
                    id: fieldsColumn
                    width: fieldsFlick.width - 10
                    spacing: 14
                    // Another action has other fields: the ones below move along.
                    Glides {}

                    // Parameter inputs for parameterized actions
                    Column {
                        width: parent.width
                        spacing: 6
                        visible: (!page.onMac && editorSheet.actionKind === "shortcut")
                              || editorSheet.actionKind === "open_url"
                              || (!page.onMac && editorSheet.actionKind === "type_text")
                              || editorSheet.actionKind === "launch_app"
                              || editorSheet.actionKind === "run_command"

                        // Modifiers for Shortcut
                        Row {
                            visible: editorSheet.actionKind === "shortcut"
                            spacing: 8
                            Chip {
                                interactive: true
                                selected: editorSheet.modCtrl
                                text: qsTranslate("DeckPage", "Ctrl")
                                onClicked: editorSheet.modCtrl = !editorSheet.modCtrl
                            }
                            Chip {
                                interactive: true
                                selected: editorSheet.modAlt
                                text: qsTranslate("DeckPage", "Alt")
                                onClicked: editorSheet.modAlt = !editorSheet.modAlt
                            }
                            Chip {
                                interactive: true
                                selected: editorSheet.modShift
                                text: qsTranslate("DeckPage", "Shift")
                                onClicked: editorSheet.modShift = !editorSheet.modShift
                            }
                            Chip {
                                interactive: true
                                selected: editorSheet.modWin
                                text: Qt.platform.os === "linux" ? qsTranslate("DeckPage", "Super") : qsTranslate("DeckPage", "Win")
                                onClicked: editorSheet.modWin = !editorSheet.modWin
                            }
                        }

                        Txt {
                            role: "bodySmall"
                            muted: true
                            visible: editorSheet.actionKind !== "shortcut"
                            text: editorSheet.actionKind === "open_url" ? qsTranslate("DeckPage", "Website address (https://…):")
                                : editorSheet.actionKind === "type_text" ? qsTranslate("DeckPage", "Text to type:")
                                : editorSheet.actionKind === "launch_app" ? (page.onMac ? qsTranslate("DeckPage", "Launch app") : Qt.platform.os === "linux" ? qsTranslate("DeckPage", "Application or launcher path (/usr/bin/…, .desktop, or .AppImage):") : qsTranslate("DeckPage", "Application or shortcut path (.exe or .lnk):"))
                                : page.onMac ? qsTranslate("DeckPage", "Shell command to run on this Mac:") : qsTranslate("DeckPage", "Shell command to run on this PC:")
                        }

                        DeckKeyField {
                            objectName: "deckKeyField"
                            visible: editorSheet.actionKind === "shortcut"
                            width: parent.width
                            key: editorSheet.paramValue
                            ctrl: editorSheet.modCtrl
                            alt: editorSheet.modAlt
                            shift: editorSheet.modShift
                            win: editorSheet.modWin
                            onTyped: (name) => editorSheet.paramValue = name
                            onPressed: (name, ctrl, alt, shift, win) => {
                                editorSheet.paramValue = name
                                editorSheet.modCtrl = ctrl
                                editorSheet.modAlt = alt
                                editorSheet.modShift = shift
                                editorSheet.modWin = win
                            }
                        }

                        Row {
                            width: parent.width
                            spacing: 8
                            visible: editorSheet.actionKind !== "shortcut"

                            Rectangle {
                                width: editorSheet.actionKind === "launch_app" ? parent.width - browseBtn.width - 8 : parent.width
                                height: 36
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHigh
                                border.width: paramInput.activeFocus ? 2 : 1
                                border.color: paramInput.activeFocus ? Theme.primary : Theme.outlineVariant

                                Field {
                                    id: paramInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 12
                                    anchors.rightMargin: 12
                                    verticalAlignment: TextInput.AlignVCenter
                                    font.family: editorSheet.actionKind === "run_command"
                                        ? Theme.fontMono : Theme.fontUi
                                    font.pixelSize: Theme.textPx(13)
                                    text: editorSheet.paramValue
                                    onTextEdited: editorSheet.paramValue = text
                                    Accessible.name: qsTranslate("DeckPage", "Action parameter")
                                }
                            }

                            Button {
                                id: browseBtn
                                visible: editorSheet.actionKind === "launch_app"
                                variant: "tonal"
                                size: "sm"
                                iconPath: Icons.folder
                                text: qsTranslate("DeckPage", "Browse…")
                                onClicked: appFilePicker.open()
                            }
                        }

                        Txt {
                            objectName: "deckStaysHereNote"
                            visible: !page.onMac && (editorSheet.actionKind === "launch_app" || editorSheet.actionKind === "run_command")
                            width: parent.width
                            wrapMode: Text.WordWrap
                            role: "bodySmall"
                            muted: true
                            text: qsTranslate("DeckPage", "The path or command stays on this PC.")
                        }

                        Txt {
                            visible: !page.onMac && editorSheet.actionKind === "run_command"
                            width: parent.width
                            wrapMode: Text.WordWrap
                            role: "bodySmall"
                            color: Theme.warning
                            text: qsTranslate("DeckPage", "Phones can run this only if Run Deck shell commands is on in Settings › Control.")
                        }
                    }

                    GroupPicker {
                        objectName: "deckGroupPicker"
                        groups: editorSheet.page.appGroups
                        width: parent.width
                        visible: editorSheet.actionKind === "app_group"
                        chosen: editorSheet.paramValue
                        onPicked: (group) => {
                            editorSheet.paramValue = group.id
                            // Named after the group, unless it has a name of its own.
                            if (!editorSheet.labelCustomized)
                                editorSheet.tileLabel = group.name
                        }
                    }

                    // What the touchpad tile does, as nothing here shows it (#1704).
                    Txt {
                        objectName: "deckTouchpadNote"
                        visible: !page.onMac && editorSheet.actionKind === "touchpad"
                        width: parent.width
                        wrapMode: Text.WordWrap
                        elide: Text.ElideNone
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("DeckPage", "Opens a touchpad on the phone. Needs NectarLink 0.1.8 there.")
                    }

                    // A macro's steps (#490): each an action, then a wait before the next.
                    // An on/off tile's two actions use the same rows (#640).
                    Column {
                        width: parent.width
                        spacing: 6
                        visible: editorSheet.actionKind === "macro" || editorSheet.isToggle

                        Txt {
                            width: parent.width
                            wrapMode: Text.WordWrap
                            role: "bodySmall"
                            muted: true
                            visible: !page.onMac || !editorSheet.isToggle
                            text: editorSheet.isToggle
                                ? qsTranslate("DeckPage", "Each press runs the other one.")
                                : qsTranslate("DeckPage", "Waits can be 10 seconds each, 30 in all.")
                        }

                        Repeater {
                            model: editorSheet.macroSteps
                            delegate: Rectangle {
                                id: stepRow
                                required property var modelData
                                required property int index
                                // An on/off place not chosen yet has no row.
                                readonly property bool chosen: !!modelData
                                readonly property string kind: chosen ? modelData.kind : ""
                                readonly property bool hasParam: kind === "shortcut" || kind === "open_url"
                                    || kind === "type_text" || kind === "launch_app" || kind === "run_command"
                                visible: chosen
                                width: parent.width
                                height: chosen ? stepCol.implicitHeight + 16 : 0
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHigh

                                Column {
                                    id: stepCol
                                    anchors.left: parent.left
                                    anchors.leftMargin: 10
                                    y: 8
                                    width: parent.width - 20
                                    spacing: 6

                                    Row {
                                        width: parent.width
                                        spacing: 4
                                        Txt {
                                            width: parent.width - stepButtons.width - 4
                                            anchors.verticalCenter: parent.verticalCenter
                                            elide: Text.ElideRight
                                            role: "label"
                                            text: !editorSheet.isToggle
                                                ? qsTranslate("DeckPage", "%1. %2").arg(stepRow.index + 1).arg(page.choiceLabel(stepRow.kind))
                                                : stepRow.index === 0
                                                    ? qsTranslate("DeckPage", "Turning on: %1").arg(page.choiceLabel(stepRow.kind))
                                                    : qsTranslate("DeckPage", "Turning off: %1").arg(page.choiceLabel(stepRow.kind))
                                        }
                                        Row {
                                            id: stepButtons
                                            spacing: 0
                                            IconButton {
                                                visible: !editorSheet.isToggle
                                                iconPath: Icons.chevronUp
                                                label: qsTranslate("DeckPage", "Move step up")
                                                enabled: stepRow.index > 0
                                                onClicked: editorSheet.moveStep(stepRow.index, -1)
                                            }
                                            IconButton {
                                                visible: !editorSheet.isToggle
                                                iconPath: Icons.chevronDown
                                                label: qsTranslate("DeckPage", "Move step down")
                                                enabled: stepRow.index < editorSheet.macroSteps.length - 1
                                                onClicked: editorSheet.moveStep(stepRow.index, 1)
                                            }
                                            IconButton {
                                                iconPath: Icons.close
                                                label: editorSheet.isToggle ? qsTranslate("DeckPage", "Choose another action") : qsTranslate("DeckPage", "Remove step")
                                                onClicked: editorSheet.removeStep(stepRow.index)
                                            }
                                        }
                                    }

                                    Row {
                                        visible: !page.onMac && stepRow.kind === "shortcut"
                                        spacing: 6
                                        Chip {
                                            interactive: true
                                            selected: !!stepRow.modelData.ctrl
                                            text: qsTranslate("DeckPage", "Ctrl")
                                            onClicked: editorSheet.changeStep(stepRow.index, "ctrl", !stepRow.modelData.ctrl)
                                        }
                                        Chip {
                                            interactive: true
                                            selected: !!stepRow.modelData.alt
                                            text: qsTranslate("DeckPage", "Alt")
                                            onClicked: editorSheet.changeStep(stepRow.index, "alt", !stepRow.modelData.alt)
                                        }
                                        Chip {
                                            interactive: true
                                            selected: !!stepRow.modelData.shift
                                            text: qsTranslate("DeckPage", "Shift")
                                            onClicked: editorSheet.changeStep(stepRow.index, "shift", !stepRow.modelData.shift)
                                        }
                                        Chip {
                                            interactive: true
                                            selected: !!stepRow.modelData.win
                                            text: Qt.platform.os === "linux" ? qsTranslate("DeckPage", "Super") : qsTranslate("DeckPage", "Win")
                                            onClicked: editorSheet.changeStep(stepRow.index, "win", !stepRow.modelData.win)
                                        }
                                    }

                                    GroupPicker {
                                        groups: editorSheet.page.appGroups
                                        width: parent.width
                                        visible: stepRow.kind === "app_group"
                                        chosen: stepRow.chosen ? (stepRow.modelData.param || "") : ""
                                        onPicked: (group) => editorSheet.changeStep(stepRow.index, "param", group.id)
                                    }

                                    Row {
                                        width: parent.width
                                        spacing: 8
                                        Rectangle {
                                            visible: stepRow.hasParam && (!page.onMac || page.canTest(stepRow.modelData))
                                            width: parent.width - (waitBox.visible ? waitBox.width + 8 : 0)
                                            height: 32
                                            radius: Theme.radiusSm
                                            color: Theme.surfaceContainer
                                            border.width: stepParam.activeFocus ? 2 : 1
                                            border.color: stepParam.activeFocus ? Theme.primary : Theme.outlineVariant
                                            Field {
                                                id: stepParam
                                                anchors.fill: parent
                                                anchors.leftMargin: 10
                                                anchors.rightMargin: 10
                                                verticalAlignment: TextInput.AlignVCenter
                                                font.family: stepRow.kind === "run_command" || stepRow.kind === "shortcut"
                                                    ? Theme.fontMono : Theme.fontUi
                                                font.pixelSize: Theme.textPx(13)
                                                text: stepRow.modelData.param || ""
                                                onTextEdited: editorSheet.typeStep(stepRow.index, "param", text)
                                                Accessible.name: qsTranslate("DeckPage", "Step %1 value").arg(stepRow.index + 1)
                                            }
                                        }
                                        Row {
                                            id: waitBox
                                            spacing: 6
                                            visible: !editorSheet.isToggle && stepRow.index < editorSheet.macroSteps.length - 1
                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                role: "bodySmall"
                                                muted: true
                                                text: qsTranslate("DeckPage", "then wait")
                                            }
                                            Rectangle {
                                                width: 56
                                                height: 32
                                                radius: Theme.radiusSm
                                                color: Theme.surfaceContainer
                                                border.width: waitInput.activeFocus ? 2 : 1
                                                border.color: waitInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                                Field {
                                                    id: waitInput
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 8
                                                    anchors.rightMargin: 8
                                                    verticalAlignment: TextInput.AlignVCenter
                                                    horizontalAlignment: TextInput.AlignRight
                                                    font.pixelSize: Theme.textPx(13)
                                                    text: ((stepRow.modelData.delay || 0) / 1000).toString()
                                                    onTextEdited: {
                                                        const seconds = Number(text.replace(",", "."))
                                                        editorSheet.typeStep(stepRow.index, "delay",
                                                            Math.round(Math.min(10, Math.max(0, isNaN(seconds) ? 0 : seconds)) * 1000))
                                                    }
                                                    // What was taken: 0 for a word, 10 for more.
                                                    onEditingFinished: text = ((editorSheet.macroSteps[stepRow.index].delay || 0) / 1000).toString()
                                                    Accessible.name: qsTranslate("DeckPage", "Seconds to wait after step %1").arg(stepRow.index + 1)
                                                }
                                            }
                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                role: "bodySmall"
                                                muted: true
                                                text: qsTranslate("DeckPage", "seconds")
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Txt {
                            visible: editorSheet.isToggle ? editorSheet.toggleGap >= 0 : editorSheet.macroSteps.length < 16
                            text: editorSheet.isToggle
                                ? (editorSheet.toggleGap === 0 ? qsTranslate("DeckPage", "Choose what turning it on does:") : qsTranslate("DeckPage", "Choose what turning it off does:"))
                                : editorSheet.macroSteps.length === 0 ? qsTranslate("DeckPage", "Add a step:") : qsTranslate("DeckPage", "Add another step:")
                            role: "bodySmall"
                            muted: true
                        }
                        Flow {
                            visible: editorSheet.isToggle ? editorSheet.toggleGap >= 0 : editorSheet.macroSteps.length < 16
                            width: parent.width
                            spacing: 6
                            Repeater {
                                model: page.stepChoices
                                delegate: Chip {
                                    required property var modelData
                                    interactive: true
                                    text: modelData.label
                                    onClicked: editorSheet.addStep(modelData.id)
                                }
                            }
                        }
                        Txt {
                            visible: !page.onMac && editorSheet.macroSteps.some(s => s && s.kind === "run_command")
                            width: parent.width
                            wrapMode: Text.WordWrap
                            role: "bodySmall"
                            color: Theme.warning
                            text: qsTranslate("DeckPage", "Phones can run this only if Run Deck shell commands is on in Settings › Control.")
                        }
                    }

                    Txt {
                        visible: !page.onMac && (editorSheet.actionKind === "restart_pc" || editorSheet.actionKind === "shut_down_pc")
                        width: parent.width
                        wrapMode: Text.WordWrap
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("DeckPage", "The phone asks first. Apps with unsaved work can still stop it.")
                    }

                    // Tile Label Input
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTranslate("DeckPage", "Label"); role: "label"; muted: true }
                        Rectangle {
                            width: parent.width
                            height: 36
                            radius: Theme.radiusSm
                            color: Theme.surfaceContainerHigh
                            border.width: labelInput.activeFocus ? 2 : 1
                            border.color: labelInput.activeFocus ? Theme.primary : Theme.outlineVariant

                            Field {
                                id: labelInput
                                anchors.fill: parent
                                anchors.leftMargin: 12
                                anchors.rightMargin: 12
                                verticalAlignment: TextInput.AlignVCenter
                                text: editorSheet.tileLabel
                                onTextEdited: {
                                    editorSheet.tileLabel = text
                                    editorSheet.labelCustomized = true
                                }
                                Accessible.name: qsTranslate("DeckPage", "Tile label")
                            }
                        }
                    }

                    // Icon Picker
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTranslate("DeckPage", "Icon"); role: "label"; muted: true }
                        Flow {
                            width: parent.width
                            spacing: 5
                            Repeater {
                                model: page.iconChoices
                                delegate: Rectangle {
                                    id: iconCell
                                    required property string modelData
                                    readonly property bool chosen: editorSheet.tileIcon === modelData
                                    width: 32; height: 32
                                    radius: Theme.radiusSm
                                    activeFocusOnTab: true
                                    color: chosen ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                                    border.width: chosen || Theme.focusVisible(iconCell) ? 2 : 0
                                    border.color: Theme.primary
                                    Accessible.role: Accessible.RadioButton
                                    // "mic_off" as words.
                                    Accessible.name: modelData.replace(/_/g, " ")
                                    Accessible.checked: chosen
                                    Accessible.onPressAction: editorSheet.tileIcon = modelData
                                    Keys.onPressed: (event) => {
                                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                            editorSheet.tileIcon = modelData
                                            event.accepted = true
                                        }
                                    }
                                    Icon {
                                        anchors.centerIn: parent
                                        size: 18
                                        name: page.iconPathFor(modelData, "")
                                        color: chosen ? Theme.secondaryContainerContent : Theme.surfaceContent
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: editorSheet.tileIcon = modelData }
                                }
                            }
                        }
                    }

                    // Picture: shown instead of the icon, here and on phones (#490).
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTranslate("DeckPage", "Picture"); role: "label"; muted: true }
                        Row {
                            spacing: 8
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTranslate("DeckPage", "Choose…")
                                busy: editorSheet.choosingImage
                                onClicked: imagePicker.open()
                            }
                            Button {
                                visible: editorSheet.tileImage.length > 0 && !editorSheet.choosingImage
                                variant: "text"
                                size: "sm"
                                text: qsTranslate("DeckPage", "Remove")
                                onClicked: {
                                    editorSheet.tileImage = ""
                                    editorSheet.tileImageUrl = ""
                                }
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: editorSheet.choosingImage ? qsTranslate("DeckPage", "Getting the picture ready…")
                                    : !page.onMac && editorSheet.tileImage.length > 0 ? qsTranslate("DeckPage", "Shown instead of the icon, here and on phones.")
                                    : qsTranslate("DeckPage", "Optional. Square pictures look best.")
                            }
                        }
                    }

                    Txt {
                        visible: editorSheet.errorText.length > 0
                        width: parent.width
                        wrapMode: Text.WordWrap
                        role: "bodySmall"
                        color: Theme.error
                        text: editorSheet.errorText
                    }
                }
            }
        }
    }

    // ---- Always in sight ----
    footer: Item {
        anchors.fill: parent

        Row {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            visible: editorSheet.tileId.length > 0

            Button {
                objectName: "deckDelete"
                variant: editorSheet.confirmDelete ? "danger" : "text"
                size: "sm"
                iconPath: Icons.trash
                text: editorSheet.confirmDelete ? qsTranslate("DeckPage", "Delete this tile") : qsTranslate("DeckPage", "Delete")
                armAfterMs: editorSheet.confirmDelete ? 500 : 0
                onClicked: {
                    if (!editorSheet.confirmDelete) {
                        editorSheet.confirmDelete = true
                        return
                    }
                    DeckController.removeTile(page.currentPage.id, editorSheet.tileId)
                    editorSheet.close()
                }
            }
            Button {
                // Testing one of these would really restart or shut down this PC.
                visible: page.canTest(page.currentTiles.find(tile => tile.id === editorSheet.tileId))
                variant: "tonal"
                size: "sm"
                iconPath: Icons.bolt
                text: qsTranslate("DeckPage", "Test")
                onClicked: DeckController.testTile(editorSheet.tileId)
            }
        }

        Row {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8

            Button {
                variant: "text"
                text: qsTranslate("DeckPage", "Cancel")
                onClicked: editorSheet.close()
            }
            Button {
                variant: "fill"
                text: qsTranslate("DeckPage", "Save")
                // Not before a chosen picture is ready.
                enabled: !editorSheet.choosingImage
                onClicked: {
                    const err = DeckController.saveTile(
                        page.currentPage.id,
                        editorSheet.tileId,
                        page.savedName(editorSheet.actionKind, editorSheet.tileLabel),
                        editorSheet.tileIcon,
                        editorSheet.tileColor,
                        editorSheet.actionKind,
                        editorSheet.paramValue,
                        editorSheet.modCtrl,
                        editorSheet.modAlt,
                        editorSheet.modShift,
                        editorSheet.modWin,
                        editorSheet.tileImage
                    )
                    if (err.length > 0) {
                        editorSheet.errorText = err
                    } else {
                        editorSheet.close()
                    }
                }
            }
        }
    }
}
