// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, General: language, startup, tray and Nectar Island.
SettingsSection {
    required property Item page
    required property OnDemand languageSheet
    required property TrayActionSheet trayActionSheet

    settingsSection: "general"
    iconPath: page.category("general").icon
    title: page.sectionTitle("general")
    subtitle: page.category("general").subtitle
    groupLabel: page.groupLabelFor("general")
    onePage: page.onePage
    shown: page.sectionShown("general")
    isNew: page.newSections.indexOf("general") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("general")

    SettingsBody {
        Card {
            width: parent.width
            Column {
                width: parent.width

                // Language: the system's, English, or another one the app
                // speaks, picked from a list (each named in its own language).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.globe
                    title: qsTranslate("SettingsPage", "Language")
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "NectarLink follows Windows unless you pick one.")
                        : qsTranslate("SettingsPage", "NectarLink follows the system unless you pick one.")
                    Segmented {
                        readonly property var other: page.languages.find(
                            (l) => l.code === Preferences.language && l.code !== "en")
                        options: [
                            { value: "", label: qsTranslate("SettingsPage", "System") },
                            { value: "en", label: "English" },
                            other ? { value: other.code, label: other.name }
                                  : { value: "more", label: qsTranslate("SettingsPage", "More") }
                        ]
                        value: Preferences.language
                        onPicked: (v) => {
                            if (v === "" || v === "en")
                                Preferences.language = v
                            else
                                languageSheet.load().show()
                        }
                    }
                }

                // Arabic and Persian: which side the app starts from (#1696).
                Divider { width: parent.width; visible: Theme.arabic }
                ListRow {
                    objectName: "directionRow"
                    width: parent.width
                    // Search doesn't list it in other languages.
                    readonly property bool platformExcluded: !Theme.arabic
                    visible: !platformExcluded
                    title: qsTranslate("SettingsPage", "Direction")
                    description: qsTranslate("SettingsPage", "Which side menus and buttons start from. Texts still read right to left.")
                    Segmented {
                        objectName: "directionChoice"
                        options: [
                            { value: "", label: qsTranslate("SettingsPage", "The language's own") },
                            { value: "ltr", label: qsTranslate("SettingsPage", "Left to right") }
                        ]
                        value: Preferences.layoutDirection
                        onPicked: (v) => Preferences.layoutDirection = v
                    }
                }

                Divider { width: parent.width }

                // Row 1: Start with Windows | When closing the window
                Item {
                    id: startupPairRow
                    width: parent.width
                    readonly property bool splitCols: width >= 460
                    readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                    implicitHeight: splitCols
                        ? Math.max(startWinRow.implicitHeight, closeChoiceRow.implicitHeight)
                        : (startWinRow.implicitHeight + 1 + closeChoiceRow.implicitHeight)

                    ListRow {
                        id: startWinRow
                        // Side by side, the first on the right in a right-to-left language.
                        x: startupPairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: startupPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                        width: startupPairRow.colWidth
                        iconPath: StrokeIcons.power
                        title: Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "Start with Windows") : qsTranslate("SettingsPage", "Start at login")
                        description: !Preferences.startWithWindows && AppController.startBlocked()
                            ? qsTr("Turned off in Windows' startup apps. Turn it on here to allow it again.")
                            : Preferences.hideTrayIcon
                            ? qsTranslate("SettingsPage", "Launch in the background when you sign in.")
                            : (page.onMac
                                ? qsTranslate("SettingsPage", "Launch in the menu bar when you sign in.")
                                : qsTranslate("SettingsPage", "Launch in the tray when you sign in."))
                        Toggle {
                            id: startSwitch
                            label: Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "Start with Windows") : qsTranslate("SettingsPage", "Start at login")
                            checked: Preferences.startWithWindows
                            onToggled: (on) => Preferences.startWithWindows = on
                            // The system refused it: the setting is back, the switch says why.
                            Connections {
                                target: Preferences
                                function onSwitchFailed(key, reason) {
                                    if (key === "startWithWindows")
                                        startSwitch.reject(reason)
                                }
                            }
                        }
                    }

                    Rectangle {
                        visible: startupPairRow.splitCols
                        x: Math.floor(parent.width / 2)
                        y: 8
                        width: 1
                        height: Math.max(24, parent.height - 16)
                        color: Theme.outlineVariant
                    }

                    Divider {
                        visible: !startupPairRow.splitCols
                        y: startWinRow.implicitHeight
                        width: parent.width
                    }

                    CloseChoiceRow {
                        id: closeChoiceRow
                        // settings:general:on-close (the first-close question, the Island menu).
                        objectName: "on-close"
                        x: startupPairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: startupPairRow.splitCols
                            ? Math.round((parent.height - height) / 2)
                            : (startWinRow.implicitHeight + 1)
                        width: startupPairRow.colWidth
                        trayAvailable: page.trayAvailable
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    id: hideTrayRow
                    // settings:general:hide-tray-icon
                    objectName: "hide-tray-icon"
                    width: parent.width
                    iconPath: StrokeIcons.eyeOff
                    newKey: "hide-tray-icon"
                    title: page.onMac
                        ? qsTranslate("SettingsPage", "Hide menu bar icon")
                        : qsTranslate("SettingsPage", "Hide tray icon")
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "NectarLink keeps running. Open it from the Start menu, or start it again.")
                        : page.onMac
                            ? qsTranslate("SettingsPage", "NectarLink keeps running and stays in the Dock. Nectar Island can only float as a pill.")
                            : qsTranslate("SettingsPage", "NectarLink keeps running. Open it from your app launcher, or start it again.")
                    readonly property string searchKeywords: qsTranslate("SettingsPage", "tray menu bar icon")
                    Toggle {
                        id: hideTraySwitch
                        objectName: "hideTrayIconSwitch"
                        label: hideTrayRow.title
                        checked: Preferences.hideTrayIcon
                        onToggled: (on) => Preferences.hideTrayIcon = on
                    }
                }

                Column {
                    id: trayOptionsBlock
                    objectName: "trayOptionsBlock"
                    visible: !Preferences.hideTrayIcon
                    width: parent.width
                    spacing: 0

                    Divider { width: parent.width }

                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.palette
                        title: qsTranslate("SettingsPage", "Tray icon")
                        description: Qt.platform.os === "windows"
                            ? qsTranslate("SettingsPage", "One color turns white or black to match the taskbar.")
                            : Qt.platform.os === "osx"
                                ? qsTranslate("SettingsPage", "One color turns white or black to match the menu bar.")
                                : qsTranslate("SettingsPage", "One color takes the panel's colors where the desktop recolors tray icons, as KDE Plasma does.")
                        Segmented {
                            options: [
                                { value: "colour", label: qsTranslate("SettingsPage", "Color") },
                                { value: "one", label: qsTranslate("SettingsPage", "One color") }
                            ]
                            value: Preferences.trayOneColour ? "one" : "colour"
                            onPicked: (val) => Preferences.trayOneColour = val === "one"
                        }
                    }

                    Column {
                        readonly property bool platformExcluded: page.onMac
                        visible: !platformExcluded
                        width: parent.width
                        spacing: 0

                        Divider { width: parent.width }

                        TrayClickRows {
                            width: parent.width
                            picker: trayActionSheet
                        }

                        Column {
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            ListRow {
                                id: trayHoverRow
                                width: parent.width
                                iconPath: StrokeIcons.window
                                title: qsTranslate("SettingsPage", "Tray hover")
                                description: qsTranslate("SettingsPage", "Rest the pointer on the tray icon to show Now playing. It replaces the icon's tooltip.")
                                Segmented {
                                    maxWidth: Math.max(180, trayHoverRow.width - 32)
                                    options: [
                                        { value: "off", label: qsTranslate("SettingsPage", "Off") },
                                        { value: "flyout", label: qsTranslate("SettingsPage", "Now playing") }
                                    ]
                                    value: Preferences.trayHover
                                    onPicked: (val) => Preferences.trayHover = val
                                }
                            }

                            Divider { width: parent.width }

                            ListRow {
                                id: trayWheelRow
                                width: parent.width
                                iconPath: StrokeIcons.volumeUp
                                title: qsTranslate("SettingsPage", "Tray mouse wheel")
                                description: qsTranslate("SettingsPage", "Scroll over the tray icon to change the volume of what's playing. The phone comes first when both play.")
                                Segmented {
                                    maxWidth: Math.max(180, trayWheelRow.width - 32)
                                    options: [
                                        { value: "none", label: qsTranslate("SettingsPage", "Nothing") },
                                        { value: "volume", label: qsTranslate("SettingsPage", "Volume") }
                                    ]
                                    value: Preferences.trayWheel
                                    onPicked: (val) => Preferences.trayWheel = val
                                }
                            }
                        }
                    }
                }

                Column {
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    spacing: 0

                    Divider { width: parent.width }

                    MediaTrayRows {
                        width: parent.width
                        picker: trayActionSheet
                    }
                }
            }
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.island
                    title: qsTranslate("SettingsPage", "Nectar Island")
                    description: page.canUseMenuBarIsland
                        ? qsTranslate("SettingsPage", "Live calls, transfers and media in the menu bar, or as a floating pill.")
                        : qsTranslate("SettingsPage", "Top-screen pill for calls, transfers and media.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Nectar Island")
                        checked: page.islandOn
                        onToggled: (on) => page.setIslandOn(on)
                    }
                }

                // Sub-row: Granular Nectar Island triggers (Calls, Transfers, Media, Notifications)
                Column {
                    id: islandTriggersBlock
                    visible: page.islandOn
                    width: parent.width
                    spacing: 0

                    Divider { width: parent.width; visible: islandStyleRow.visible }

                    // On a Mac: on the menu bar icon, as macOS shows its Live
                    // Activities, or the floating pill (off unless chosen).
                    ListRow {
                        id: islandStyleRow
                        readonly property bool platformExcluded: !page.onMac
                        visible: !platformExcluded && !Preferences.hideTrayIcon
                        width: parent.width
                        objectName: "island-style"
                        title: qsTranslate("SettingsPage", "Island style")
                        description: qsTranslate("SettingsPage", "On the menu bar icon, like the Mac's own Live Activities, or as a pill floating below the menu bar.")
                        Segmented {
                            maxWidth: Math.max(180, islandStyleRow.width - 32)
                            options: [
                                { value: "menubar", label: qsTranslate("SettingsPage", "In the menu bar") },
                                { value: "floating", label: qsTranslate("SettingsPage", "Floating") }
                            ]
                            value: Preferences.nectarIsland ? "floating" : "menubar"
                            onPicked: (val) => page.setIslandStyle(val)
                        }
                    }

                    Divider { width: parent.width; visible: islandShowRow.visible }

                    // #1310: always, while something's on, or only a moment.
                    // Turning Nectar Island off above is "never".
                    ListRow {
                        id: islandShowRow
                        visible: !page.islandInMenuBar
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island shows")
                        newKey: "island-show"
                        description: qsTranslate("SettingsPage", "Always, while something's on, or for a few seconds when something starts. Calls stay shown.")
                        Segmented {
                            maxWidth: Math.max(180, islandShowRow.width - 32)
                            options: [
                                { value: "always", label: qsTranslate("SettingsPage", "Always") },
                                { value: "activity", label: qsTranslate("SettingsPage", "While something's on") },
                                { value: "brief", label: qsTranslate("SettingsPage", "Briefly") }
                            ]
                            value: Preferences.nectarIslandShow === "always" || Preferences.nectarIslandShow === "brief"
                                ? Preferences.nectarIslandShow : "activity"
                            onPicked: (val) => Preferences.nectarIslandShow = val
                        }
                    }

                    Divider { width: parent.width }

                    ListRow {
                        id: islandTriggersRow
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island triggers")
                        description: page.islandInMenuBar
                            ? qsTranslate("SettingsPage", "Choose what shows in the menu bar. Notifications stay banners.")
                            : qsTranslate("SettingsPage", "Choose when the top pill appears.")

                        Flow {
                            id: islandTriggersRowItems
                            width: islandTriggersRow.fullRoom
                            spacing: 8

                            Repeater {
                                model: [
                                    { key: "calls", label: qsTranslate("SettingsPage", "Calls"), icon: StrokeIcons.call },
                                    { key: "transfers", label: qsTranslate("SettingsPage", "Transfers"), icon: StrokeIcons.send },
                                    { key: "media", label: qsTranslate("SettingsPage", "Media"), icon: StrokeIcons.music },
                                    { key: "notifications", label: qsTranslate("SettingsPage", "Alerts"), icon: StrokeIcons.bell }
                                ].filter((t) => !page.islandInMenuBar || t.key !== "notifications")
                                // One target per chip: a click anywhere, Space or
                                // Enter flips it; the switch in it only shows it.
                                delegate: Rectangle {
                                    id: trigChip
                                    objectName: "triggerChip:" + modelData.key
                                    required property var modelData
                                    readonly property bool active: {
                                        if (modelData.key === "calls") return Preferences.nectarIslandCalls
                                        if (modelData.key === "transfers") return Preferences.nectarIslandTransfers
                                        if (modelData.key === "media") return Preferences.nectarIslandMedia
                                        return Preferences.nectarIslandNotifications
                                    }
                                    function toggleTrigger(nextVal) {
                                        if (modelData.key === "calls") Preferences.nectarIslandCalls = nextVal
                                        else if (modelData.key === "transfers") Preferences.nectarIslandTransfers = nextVal
                                        else if (modelData.key === "media") Preferences.nectarIslandMedia = nextVal
                                        else Preferences.nectarIslandNotifications = nextVal
                                    }
                                    // What it shows: the switch's state, which moves on the click.
                                    readonly property bool shownOn: trigSwitch.shownOn
                                    height: 30
                                    width: trigChipRow.implicitWidth + 16
                                    radius: 15
                                    color: shownOn
                                        ? (Theme.glass ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.16) : Theme.secondaryContainer)
                                        : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
                                    border.width: Theme.focusVisible(trigChip) ? 2 : 1
                                    border.color: shownOn || Theme.focusVisible(trigChip) ? Theme.primary : Theme.cardBorder
                                    activeFocusOnTab: true

                                    Accessible.role: Accessible.CheckBox
                                    Accessible.name: modelData.label
                                    Accessible.checkable: true
                                    Accessible.checked: shownOn
                                    Accessible.onToggleAction: trigSwitch.flip()
                                    Accessible.onPressAction: trigSwitch.flip()
                                    Keys.onPressed: (event) => {
                                        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                            event.accepted = true
                                            if (!event.isAutoRepeat)
                                                trigSwitch.flip()
                                        }
                                    }

                                    Behavior on color { ColorAnimation { duration: Theme.fadeFast } }
                                    Behavior on border.color { ColorAnimation { duration: Theme.fadeFast } }

                                    Row {
                                        id: trigChipRow
                                        anchors.centerIn: parent
                                        spacing: 5

                                        StrokeIcon {
                                            anchors.verticalCenter: parent.verticalCenter
                                            width: 13; height: 13
                                            stroke: 1.9
                                            path: trigChip.modelData.icon
                                            color: trigChip.shownOn ? Theme.primary : Theme.surfaceContentVariant
                                        }

                                        Txt {
                                            anchors.verticalCenter: parent.verticalCenter
                                            role: "caption"
                                            weight: 600
                                            text: trigChip.modelData.label
                                            color: trigChip.shownOn ? Theme.surfaceContent : Theme.surfaceContentVariant
                                        }

                                        Toggle {
                                            id: trigSwitch
                                            objectName: "triggerSwitch:" + trigChip.modelData.key
                                            anchors.verticalCenter: parent.verticalCenter
                                            // Drawn small at its own size: a scaled one blurs.
                                            compact: true
                                            interactive: false
                                            checked: trigChip.active
                                            label: trigChip.modelData.label
                                            onToggled: (on) => trigChip.toggleTrigger(on)
                                        }
                                    }

                                    HoverHandler { cursorShape: Theme.controlCursor }
                                    TapHandler { onTapped: trigSwitch.flip() }
                                }
                            }
                        }
                    }

                    // Wayland puts windows where it likes: the pill is dragged there instead.
                    Divider { width: parent.width; visible: islandEdgeRow.visible }

                    // #472: top of the screen, or at the bottom just above the taskbar.
                    ListRow {
                        id: islandEdgeRow
                        // Only the floating pill has a place on the screen.
                        visible: (!Qt.platform.pluginName.startsWith("wayland") || AppController.layerShellSupported
                                  || AppController.onHyprland) && !page.islandInMenuBar
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island edge")
                        newKey: "island-edge"
                        description: Qt.platform.os === "windows"
                            ? qsTranslate("SettingsPage", "Top of the screen, or the bottom just above the taskbar.")
                            : Qt.platform.os === "osx"
                                ? qsTranslate("SettingsPage", "Top of the screen, or the bottom just above the Dock.")
                                : qsTranslate("SettingsPage", "Top of the screen, or the bottom just above the panel.")
                        Segmented {
                            options: [
                                { value: "top", label: qsTranslate("SettingsPage", "Top") },
                                { value: "bottom", label: qsTranslate("SettingsPage", "Bottom") }
                            ]
                            value: Preferences.nectarIslandEdge === "bottom" ? "bottom" : "top"
                            onPicked: (val) => Preferences.nectarIslandEdge = val
                        }
                    }

                    Divider { width: parent.width; visible: islandPositionRow.visible }

                    // #472: so it doesn't sit over another app's own bar.
                    ListRow {
                        id: islandPositionRow
                        visible: (!Qt.platform.pluginName.startsWith("wayland") || AppController.layerShellSupported
                                  || AppController.onHyprland) && !page.islandInMenuBar
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island position")
                        description: qsTranslate("SettingsPage", "Where the pill sits along that edge.")
                        Segmented {
                            options: [
                                { value: "left", label: qsTranslate("SettingsPage", "Left") },
                                { value: "center", label: qsTranslate("SettingsPage", "Center") },
                                { value: "right", label: qsTranslate("SettingsPage", "Right") }
                            ]
                            value: Preferences.nectarIslandPosition
                            onPicked: (val) => Preferences.nectarIslandPosition = val
                        }
                    }

                    Divider { width: parent.width; visible: islandStepAsideRow.visible }

                    // #949: like the Dynamic Island, never in the way. Only
                    // Windows can tell the Island what's under it.
                    ListRow {
                        id: islandStepAsideRow
                        visible: AppController.islandAware()
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Keep out of the way")
                        description: qsTranslate("SettingsPage", "With a window under it, the pill gets small and clicks go through to the window. Rest the pointer on it to bring it back. Hidden behind full-screen apps, except for calls.")
                        Toggle {
                            label: qsTranslate("SettingsPage", "Keep out of the way")
                            checked: Preferences.nectarIslandStepAside
                            onToggled: (on) => Preferences.nectarIslandStepAside = on
                        }
                    }

                    Divider { width: parent.width }

                    // #325: dark always, or light when the app is.
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island look")
                        description: qsTranslate("SettingsPage", "Always dark, or light and dark with the app.")
                        Segmented {
                            options: [
                                { value: "dark", label: qsTranslate("SettingsPage", "Dark") },
                                { value: "theme", label: qsTranslate("SettingsPage", "Like the app") }
                            ]
                            value: Preferences.nectarIslandLook
                            onPicked: (val) => Preferences.nectarIslandLook = val
                        }
                    }

                    Divider { width: parent.width }

                    // #785: on top of App size, for the Island alone.
                    ListRow {
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Island size")
                        newKey: "island-size"
                        description: qsTranslate("SettingsPage", "How big the Island is, on top of App size.")
                        Segmented {
                            options: [
                                { value: 85, label: qsTranslate("SettingsPage", "Small") },
                                { value: 100, label: qsTranslate("SettingsPage", "Normal") },
                                { value: 125, label: qsTranslate("SettingsPage", "Large") }
                            ]
                            value: Preferences.nectarIslandSize
                            onPicked: (val) => Preferences.nectarIslandSize = Number(val)
                        }
                    }

                    Divider { width: parent.width; visible: islandSmallRow.visible }

                    // #1310: the small pill all the time, not only over a window.
                    ListRow {
                        id: islandSmallRow
                        visible: !page.islandInMenuBar
                        width: parent.width
                        title: qsTranslate("SettingsPage", "Small pill")
                        newKey: "island-small"
                        description: qsTranslate("SettingsPage", "Keep the Island small, without words or buttons. Point at it to open it. Something new shows it whole for a few seconds.")
                        Toggle {
                            label: qsTranslate("SettingsPage", "Small pill")
                            checked: Preferences.nectarIslandSmall
                            onToggled: (on) => Preferences.nectarIslandSmall = on
                        }
                    }

                    Divider { width: parent.width; visible: islandPcMediaRow.visible }

                    // #472: Spotify, a browser, any player Windows' media controls know.
                    // Not on a Mac, which doesn't tell other apps what plays yet.
                    ListRow {
                        id: islandPcMediaRow
                        width: parent.width
                        readonly property bool platformExcluded: page.onMac
                        visible: Preferences.nectarIslandMedia && !platformExcluded
                        title: qsTranslate("SettingsPage", "This PC's players too")
                        description: qsTranslate("SettingsPage", "Also show music and videos playing on this PC. With more than one, a button switches between them.")
                        Toggle {
                            label: qsTranslate("SettingsPage", "This PC's players too")
                            checked: Preferences.nectarIslandPcMedia
                            onToggled: (on) => Preferences.nectarIslandPcMedia = on
                        }
                    }
                }
            }
        }

        // Settings to a file and back, for another PC or a reinstall (#1607).
        Card {
            width: parent.width
            ListRow {
                objectName: "settingsFileRow"
                width: parent.width
                newKey: "settings-file"
                iconPath: StrokeIcons.settingsFolder
                title: qsTranslate("SettingsPage", "Settings file")
                description: qsTranslate("SettingsPage", "Save your settings to a file, or bring them in from one on another PC. Phones, folders and passwords stay out.")
                property string searchKeywords: qsTranslate("SettingsPage", "export import backup restore move")
                Row {
                    spacing: 8
                    Button {
                        objectName: "exportSettingsButton"
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Export")
                        onClicked: page.exportSettings()
                    }
                    Button {
                        objectName: "importSettingsButton"
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Import")
                        onClicked: page.importSettings()
                    }
                }
            }
        }

        Card {
            id: quitCard
            width: parent.width
            padding: 8
            QuitRow {
                    objectName: "quitFooter"
                width: parent.width
            }
        }
    }
}
