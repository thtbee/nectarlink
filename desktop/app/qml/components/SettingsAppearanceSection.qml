// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Appearance: theme, mode, size and layout.
SettingsSection {
    required property Item page
    required property OnDemand fontSheet
    required property OnDemand railPagesSheet

    settingsSection: "appearance"
    iconPath: page.category("appearance").icon
    lightIcon: true
    title: page.sectionTitle("appearance")
    subtitle: page.category("appearance").subtitle
    groupLabel: page.groupLabelFor("appearance")
    onePage: page.onePage
    shown: page.sectionShown("appearance")
    isNew: page.newSections.indexOf("appearance") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("appearance")

    SettingsBody {
        Card {
            width: parent.width
            Column {
                width: parent.width
                ListRow {
                    width: parent.width
                    iconPath: Icons.palette
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Theme")
                    Segmented {
                        options: [
                            { value: "hive", label: qsTranslate("SettingsPage", "Hive") },
                            { value: "bloom", label: qsTranslate("SettingsPage", "Bloom") },
                            { value: "glass", label: qsTranslate("SettingsPage", "Glass") },
                            { value: "graphite", label: qsTranslate("SettingsPage", "Graphite") },
                            { value: "fluent", label: qsTranslate("SettingsPage", "Fluent") }
                        ]
                        value: Theme.hive ? "hive" : (Theme.glass ? "glass" : Preferences.theme)
                        onPicked: (value) => Preferences.theme = value
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: Icons.moon
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Mode")
                    Segmented {
                        options: [
                            { value: "system", label: qsTranslate("SettingsPage", "System") },
                            { value: "light", label: qsTranslate("SettingsPage", "Light") },
                            { value: "dark", label: qsTranslate("SettingsPage", "Dark") }
                        ]
                        value: Preferences.colorMode
                        onPicked: (value) => Preferences.colorMode = value
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: Icons.resize
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "App size")
                    description: qsTranslate("SettingsPage", "Makes everything bigger, text included. Applies when you restart NectarLink.")
                    Segmented {
                        options: [
                            { value: 100, label: "100%" },
                            { value: 110, label: "110%" },
                            { value: 125, label: "125%" },
                            { value: 150, label: "150%" }
                        ]
                        value: Preferences.uiScale
                        onPicked: (value) => Preferences.uiScale = value
                    }
                }
                Divider { width: parent.width }
                // #733: text only, live, on top of App size.
                ListRow {
                    width: parent.width
                    iconPath: Icons.text
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Text size")
                    newKey: "text-size"
                    description: qsTranslate("SettingsPage", "Makes text bigger without changing the rest.")
                    Segmented {
                        options: [
                            { value: 100, label: qsTranslate("SettingsPage", "Default") },
                            { value: 112, label: qsTranslate("SettingsPage", "Large") },
                            { value: 125, label: qsTranslate("SettingsPage", "Larger") }
                        ]
                        value: Preferences.textSize
                        onPicked: (value) => Preferences.textSize = Number(value)
                    }
                }
                Divider { width: parent.width }
                // #733, #785: the theme's font, the system's, or one picked
                // from the list (named in its own font).
                ListRow {
                    id: fontRow
                    width: parent.width
                    subRow: true
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Font")
                    newKey: "font"
                    description: qsTranslate("SettingsPage", "The theme's own font, the system's, or another one on this PC.")
                    Segmented {
                        // A picked family that's still installed; one that's
                        // gone reads as the theme's.
                        readonly property bool named: Theme.fontChoice !== "" && Theme.fontChoice !== "system"
                            && Theme.pickedFont === Theme.fontChoice
                        maxWidth: fontRow.width
                        options: [
                            { value: "", label: qsTranslate("SettingsPage", "Theme") },
                            { value: "system", label: qsTranslate("SettingsPage", "System") },
                            named ? { value: Theme.fontChoice, label: Theme.fontChoice }
                                  : { value: "more", label: qsTranslate("SettingsPage", "More") }
                        ]
                        value: Theme.fontChoice === "system" ? "system" : (named ? Theme.fontChoice : "")
                        onPicked: (v) => {
                            if (v === "" || v === "system")
                                Preferences.fontFamily = v
                            else
                                    fontSheet.load().show()
                        }
                    }
                }
                Divider { width: parent.width; visible: textDrawingRow.visible }
                // #785: how text is drawn. macOS draws it its own way.
                ListRow {
                    id: textDrawingRow
                    width: parent.width
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    subRow: true
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Text")
                    newKey: "text-drawing"
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "Sharp lines letters up with the screen's pixels. Smooth keeps their exact shapes. Automatic uses Sharp in Fluent and for Chinese and Japanese on Windows below 150% scale.")
                        : qsTranslate("SettingsPage", "Sharp lines letters up with the screen's pixels. Smooth keeps their exact shapes. Automatic uses Smooth.")
                    Segmented {
                        options: [
                            { value: "auto", label: qsTranslate("SettingsPage", "Automatic") },
                            { value: "sharp", label: qsTranslate("SettingsPage", "Sharp") },
                            { value: "smooth", label: qsTranslate("SettingsPage", "Smooth") }
                        ]
                        value: Preferences.textRendering
                        onPicked: (value) => Preferences.textRendering = value
                    }
                }
                Divider { width: parent.width }
                // #1605: System follows the desktop; On and Off decide here.
                ListRow {
                    id: reduceMotionRow
                    // settings:appearance:reduce-motion
                    objectName: "reduce-motion"
                    width: parent.width
                    iconPath: Icons.sparkle
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Reduce motion")
                    newKey: "reduce-motion"
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "Fewer animations. System follows Animation effects in Windows.")
                        : (page.onMac
                            ? qsTranslate("SettingsPage", "Fewer animations. System follows Reduce motion in macOS.")
                            : qsTranslate("SettingsPage", "Fewer animations. System follows your desktop's animation setting."))
                    readonly property string searchKeywords: qsTranslate("SettingsPage", "animations motion")
                    Segmented {
                        objectName: "reduceMotionChoice"
                        options: [
                            { value: "system", label: qsTranslate("SettingsPage", "System") },
                            { value: "on", label: qsTranslate("SettingsPage", "On") },
                            { value: "off", label: qsTranslate("SettingsPage", "Off") }
                        ]
                        value: Preferences.reduceMotion
                        onPicked: (value) => Preferences.reduceMotion = value
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    id: smoothMotionRow
                    // settings:appearance:smooth-motion
                    objectName: "smooth-motion"
                    width: parent.width
                    iconPath: Icons.refresh
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Match the screen's refresh rate")
                    description: qsTranslate("SettingsPage", "Scrolling and animations move as smoothly as this screen can show. Turn it off if they stutter.")
                    readonly property string searchKeywords: qsTranslate("SettingsPage", "animations motion")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Match the screen's refresh rate")
                        checked: Preferences.smoothMotion
                        onToggled: (on) => Preferences.smoothMotion = on
                    }
                }
                // Hive's colors are fixed, and Fluent follows Windows' accent: no seed to pick.
                Divider { width: parent.width; visible: !Theme.graphite && !Theme.hive && !Theme.fluent }
                ListRow {
                    id: colorRow
                    width: parent.width
                    visible: !Theme.graphite && !Theme.hive && !Theme.fluent
                    stackBelow: true
                    iconPath: Icons.colorDrop
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Color")
                    Column {
                        id: colorControl
                        // Wraps within the row: several phones, or long phone
                        // names, ran past its edge (#1065).
                        width: colorRow.trailingRoom
                        spacing: 8

                        Flow {
                            id: swatchesRow
                            width: parent.width
                            spacing: 8

                            // Wallpaper swatch
                            Rectangle {
                                id: wallpaperSwatch
                                readonly property bool selected: Preferences.seed === "wallpaper"
                                readonly property var wallpaperPalette: Theme.wallpaperSeed
                                    ? Theme.wallpaperSeed[Theme.dark ? "dark" : "light"] : null
                                width: 28; height: 28; radius: 14
                                activeFocusOnTab: true
                                color: wallpaperPalette ? wallpaperPalette.primary : Theme.surfaceContainerHighest
                                border.width: selected || Theme.focusVisible(wallpaperSwatch) ? 2 : 0
                                border.color: Theme.focusVisible(wallpaperSwatch) ? Theme.primary : Theme.surfaceContent
                                Accessible.role: Accessible.RadioButton
                                Accessible.name: qsTranslate("SettingsPage", "Wallpaper")
                                Accessible.checked: selected
                                Accessible.onPressAction: Preferences.seed = "wallpaper"
                                Keys.onPressed: (event) => {
                                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                        Preferences.seed = "wallpaper"
                                        event.accepted = true
                                    }
                                }
                                StrokeIcon {
                                    anchors.centerIn: parent
                                    width: 14; height: 14
                                    stroke: 2
                                    path: StrokeIcons.photo
                                    color: wallpaperSwatch.wallpaperPalette ? wallpaperSwatch.wallpaperPalette.onPrimary : Theme.surfaceContent
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: Preferences.seed = "wallpaper" }
                            }

                            // Preset seeds
                            Repeater {
                                model: Object.keys(Tokens.data.themes.bloom.seeds)
                                delegate: Rectangle {
                                    id: swatch
                                    required property string modelData
                                    readonly property bool selected: Preferences.seed === modelData
                                        || (!Theme.isPhoneSeed && !Theme.isArtworkSeed && Preferences.seed !== "wallpaper" && Theme.seed === modelData)
                                    width: 28; height: 28; radius: 14
                                    activeFocusOnTab: true
                                    color: Tokens.data.themes.bloom.seeds[modelData].seed
                                    border.width: selected || Theme.focusVisible(swatch) ? 2 : 0
                                    border.color: Theme.focusVisible(swatch) ? Theme.primary : Theme.surfaceContent
                                    Accessible.role: Accessible.RadioButton
                                    Accessible.name: page.seedName(modelData)
                                    Accessible.checked: selected
                                    Accessible.onPressAction: Preferences.seed = modelData
                                    Keys.onPressed: (event) => {
                                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                            Preferences.seed = swatch.modelData
                                            event.accepted = true
                                        }
                                    }
                                    StrokeIcon {
                                        anchors.centerIn: parent
                                        width: 14; height: 14
                                        stroke: 2
                                        path: StrokeIcons.check
                                        color: "white"
                                        visible: swatch.selected
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: Preferences.seed = swatch.modelData }
                                }
                            }

                            // Compact inline AMOLED toggle shown inside the Color row when Black seed is selected
                            Rectangle {
                                id: inlineAmoledPill
                                visible: !Theme.graphite && Preferences.seed === "black"
                                height: 28
                                width: inlineAmoledRow.implicitWidth + 16
                                radius: 14
                                color: Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh
                                border.width: Theme.glass || Preferences.amoled ? 1 : 0
                                border.color: Preferences.amoled ? Theme.primary : Theme.cardBorder

                                Row {
                                    id: inlineAmoledRow
                                    anchors.centerIn: parent
                                    spacing: 6

                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "caption"
                                        weight: 600
                                        text: qsTranslate("SettingsPage", "AMOLED")
                                        color: Preferences.amoled ? Theme.primary : Theme.surfaceContentVariant
                                    }

                                    Toggle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        // Drawn small at its own size: a scaled one blurs.
                                        compact: true
                                        checked: Preferences.amoled
                                        label: qsTranslate("SettingsPage", "Pure black (AMOLED)")
                                        onToggled: (on) => Preferences.amoled = on
                                    }
                                }
                            }
                        }

                        // Dynamic pills row: Playing media artwork + paired phone color pills
                        Flow {
                            id: phonePillsRow
                            width: parent.width
                            spacing: 8

                            // Media artwork dynamic sync pill
                            Rectangle {
                                id: artworkSwatch
                                readonly property bool selected: Theme.isArtworkSeed
                                readonly property var artworkPalette: Theme.artworkSeed
                                    ? Theme.artworkSeed[Theme.dark ? "dark" : "light"] : null
                                height: 28
                                width: artworkSwatchRow.implicitWidth + 14
                                radius: Theme.pill(height)
                                activeFocusOnTab: true
                                color: selected ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                                border.width: selected || Theme.focusVisible(artworkSwatch) ? 2 : 0
                                border.color: Theme.focusVisible(artworkSwatch) ? Theme.primary : Theme.surfaceContent
                                Accessible.role: Accessible.RadioButton
                                Accessible.name: qsTranslate("SettingsPage", "Media artwork")
                                Accessible.checked: selected
                                Accessible.onPressAction: Preferences.seed = "artwork"
                                Keys.onPressed: (event) => {
                                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                        Preferences.seed = "artwork"
                                        event.accepted = true
                                    }
                                }
                                Row {
                                    id: artworkSwatchRow
                                    anchors.centerIn: parent
                                    spacing: 6
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 18; height: 18; radius: 9
                                        color: Theme.artworkSeed && Theme.artworkSeed.seed
                                            ? Theme.artworkSeed.seed
                                            : (artworkSwatch.artworkPalette ? artworkSwatch.artworkPalette.primary : Theme.primary)
                                        StrokeIcon {
                                            anchors.centerIn: parent
                                            width: 11; height: 11
                                            stroke: 2
                                            path: StrokeIcons.music
                                            color: "white"
                                        }
                                    }
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "label"
                                        size: 12
                                        text: qsTranslate("SettingsPage", "Media artwork")
                                        color: artworkSwatch.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                                    }
                                }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: Preferences.seed = "artwork" }
                            }

                            Repeater {
                                model: Theme.phoneSeeds
                                delegate: Rectangle {
                                    id: phoneSwatch
                                    required property var modelData
                                    required property int index
                                    readonly property bool selected: Preferences.seed === modelData.key
                                        || (Preferences.seed === "phone" && index === 0)
                                        || (modelData.id.length > 0 && Preferences.seed === "phone:" + modelData.id)
                                    readonly property var phonePalette: modelData.scheme
                                        ? modelData.scheme[Theme.dark ? "dark" : "light"] : null
                                    height: 28
                                    width: phoneSwatchRow.implicitWidth + 14
                                    radius: Theme.pill(height)
                                    activeFocusOnTab: true
                                    color: selected ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                                    border.width: selected || Theme.focusVisible(phoneSwatch) ? 2 : 0
                                    border.color: Theme.focusVisible(phoneSwatch) ? Theme.primary : Theme.surfaceContent
                                    Accessible.role: Accessible.RadioButton
                                    Accessible.name: modelData.label
                                    Accessible.checked: selected
                                    Accessible.onPressAction: Preferences.seed = modelData.key
                                    Keys.onPressed: (event) => {
                                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                            Preferences.seed = phoneSwatch.modelData.key
                                            event.accepted = true
                                        }
                                    }
                                    Row {
                                        id: phoneSwatchRow
                                        anchors.centerIn: parent
                                        spacing: 6
                                        Rectangle {
                                            anchors.verticalCenter: parent.verticalCenter
                                            width: 18; height: 18; radius: 9
                                            color: phoneSwatch.modelData.scheme && phoneSwatch.modelData.scheme.seed
                                                ? phoneSwatch.modelData.scheme.seed
                                                : (phoneSwatch.phonePalette ? phoneSwatch.phonePalette.primary : Theme.primary)
                                            StrokeIcon {
                                                anchors.centerIn: parent
                                                width: 11; height: 11
                                                stroke: 2
                                                path: StrokeIcons.phone
                                                color: "white"
                                            }
                                        }
                                        Txt {
                                            anchors.verticalCenter: parent.verticalCenter
                                            // A long name ends in "…" rather than running past the row.
                                            width: Math.min(implicitWidth, Math.max(60, phonePillsRow.width - 46))
                                            role: "label"
                                            verbatim: true
                                            size: 12
                                            text: phoneSwatch.modelData.label
                                            color: phoneSwatch.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                                        }
                                    }
                                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                                    TapHandler { onTapped: Preferences.seed = phoneSwatch.modelData.key }
                                }
                            }
                        }
                    }
                }
                Divider { width: parent.width; visible: Theme.hive || appearanceBottomPair.visible || fluentBackdropRow.visible }

                // Fluent: which of Windows 11's backdrops shows behind the app.
                ListRow {
                    id: fluentBackdropRow
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: Theme.fluent && !platformExcluded
                        && !!Window.window && Window.window.systemBackdropSupported === true
                    iconPath: Icons.desktop
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Backdrop")
                    description: Preferences.fluentBackdrop === "mica_alt"
                        ? qsTranslate("SettingsPage", "More of your wallpaper's color, as in tabbed apps.")
                        : (Preferences.fluentBackdrop === "acrylic"
                            ? qsTranslate("SettingsPage", "Blurs what's behind the window.")
                            : (Preferences.fluentBackdrop === "none"
                                ? qsTranslate("SettingsPage", "Solid colors, no wallpaper tint.")
                                : qsTranslate("SettingsPage", "Tinted with your wallpaper, as in Windows' own apps.")))
                    Segmented {
                        options: [
                            { value: "mica", label: qsTranslate("SettingsPage", "Mica") },
                            { value: "mica_alt", label: qsTranslate("SettingsPage", "Mica Alt") },
                            { value: "acrylic", label: qsTranslate("SettingsPage", "Acrylic") },
                            { value: "none", label: qsTranslate("SettingsPage", "Off") }
                        ]
                        value: Preferences.fluentBackdrop
                        onPicked: (val) => Preferences.fluentBackdrop = val
                    }
                }

                // Hive: the comb's motion instead of Mica (Hive keeps its own colors).
                ListRow {
                    width: parent.width
                    visible: Theme.hive
                    iconPath: Icons.sparkle
                    lightIcon: true
                    title: qsTranslate("SettingsPage", "Animated comb")
                    description: Appearance.reduceMotion
                        ? (Preferences.reduceMotion === "on"
                            ? qsTranslate("SettingsPage", "Still while Reduce motion is on.")
                            : (Qt.platform.os === "windows"
                                ? qsTranslate("SettingsPage", "Still while animations are off in Windows.")
                                : qsTranslate("SettingsPage", "Still while animations are off in system settings.")))
                        : (Appearance.powerSaver
                            ? qsTranslate("SettingsPage", "Still while energy saver is on.")
                            : qsTranslate("SettingsPage", "The honeycomb breathes and pulses."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Animated comb")
                        checked: Preferences.combMotion
                        onToggled: (on) => Preferences.combMotion = on
                    }
                }

                // Hive: Pure black sits under Animated comb.
                Divider { width: parent.width; visible: Theme.hive && appearanceBottomPair.showGraphiteAmoled }

                // Side-by-side when Graphite Dark shows Pure Black + Mica backdrop.
                // Hive Dark shows Pure black alone (it has no Mica).
                Item {
                    id: appearanceBottomPair
                    readonly property bool showGraphiteAmoled: (Theme.graphite || Theme.hive) && Theme.dark
                    // Fluent picks its backdrop in the row above, and Glass
                    // always has its own, so the switch would say nothing true.
                    readonly property bool showMica: Qt.platform.os === "windows" && Theme.micaSwitchShown
                        && !!Window.window && Window.window.systemBackdropSupported === true
                    visible: showMica || showGraphiteAmoled
                    width: parent.width
                    readonly property bool splitCols: showGraphiteAmoled && showMica && width >= 460
                    readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                    implicitHeight: !showGraphiteAmoled
                        ? (showMica ? micaRow.implicitHeight : 0)
                        : (!showMica
                            ? graphiteAmoledRow.implicitHeight
                            : (splitCols
                                ? Math.max(graphiteAmoledRow.implicitHeight, micaRow.implicitHeight)
                                : (graphiteAmoledRow.implicitHeight + 1 + micaRow.implicitHeight)))

                    ListRow {
                        id: graphiteAmoledRow
                        visible: appearanceBottomPair.showGraphiteAmoled
                        // Side by side, the first on the right in a right-to-left language.
                        x: appearanceBottomPair.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: appearanceBottomPair.splitCols ? Math.round((parent.height - height) / 2) : 0
                        width: appearanceBottomPair.colWidth
                        iconPath: Icons.moon
                        lightIcon: true
                        title: qsTranslate("SettingsPage", "Pure black (AMOLED)")
                        description: qsTranslate("SettingsPage", "Pitch-black #000000 surfaces.")
                        Toggle {
                            checked: Preferences.amoled
                            label: qsTranslate("SettingsPage", "Pure black (AMOLED)")
                            onToggled: (on) => Preferences.amoled = on
                        }
                    }

                    Rectangle {
                        visible: appearanceBottomPair.splitCols
                        x: Math.floor(parent.width / 2)
                        y: 8
                        width: 1
                        height: Math.max(24, parent.height - 16)
                        color: Theme.outlineVariant
                    }

                    Divider {
                        visible: appearanceBottomPair.showGraphiteAmoled && appearanceBottomPair.showMica && !appearanceBottomPair.splitCols
                        y: graphiteAmoledRow.implicitHeight
                        width: parent.width
                    }

                    ListRow {
                        id: micaRow
                        readonly property bool platformExcluded: Qt.platform.os !== "windows"
                        visible: appearanceBottomPair.showMica
                        x: appearanceBottomPair.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                        y: !appearanceBottomPair.showGraphiteAmoled
                            ? 0
                            : (appearanceBottomPair.splitCols
                                ? Math.round((parent.height - height) / 2)
                                : (graphiteAmoledRow.implicitHeight + 1))
                        width: appearanceBottomPair.colWidth
                        iconPath: Icons.desktop
                        lightIcon: true
                        title: qsTranslate("SettingsPage", "Mica backdrop")
                        description: qsTranslate("SettingsPage", "Tint window with desktop wallpaper.")
                        readonly property bool blockedByAmoled: Theme.amoled
                        opacity: blockedByAmoled ? 0.5 : 1.0
                        Toggle {
                            label: qsTranslate("SettingsPage", "Mica backdrop")
                            enabled: !micaRow.blockedByAmoled
                            checked: Preferences.backdrop && !micaRow.blockedByAmoled
                            onToggled: (on) => Preferences.backdrop = on
                        }
                    }
                }
            }
        }

        // The phone on Home: the theme's look, the phone's own
        // wallpaper, or a picture from this PC.
        Card {
            width: parent.width
            PhonePictureRow {
                width: parent.width
            }
        }

        // #813: one section at a time, or all of them on one page.
        Card {
            width: parent.width
            ListRow {
                id: settingsLayoutRow
                width: parent.width
                iconPath: Icons.listBullets
                lightIcon: true
                title: qsTranslate("SettingsPage", "Settings layout")
                newKey: "settings-layout"
                description: page.wideLayout
                    ? qsTranslate("SettingsPage", "Sidebar shows one section at a time. One page lists every section, and each opens where it is.")
                    : qsTranslate("SettingsPage", "Sidebar shows one section at a time. One page lists every section, and each opens where it is. A narrow window always shows one page.")
                Segmented {
                    maxWidth: settingsLayoutRow.width
                    options: [
                        { value: "sidebar", label: qsTranslate("SettingsPage", "Sidebar") },
                        { value: "one_page", label: qsTranslate("SettingsPage", "One page") }
                    ]
                    value: Preferences.settingsLayout === "one_page" ? "one_page" : "sidebar"
                    onPicked: (v) => {
                        Preferences.settingsLayout = v
                        // Keep Appearance open and this row in view.
                        Qt.callLater(() => page.showSection("appearance", settingsLayoutRow))
                    }
                }
            }
        }

        // #476: every phone's Home back to the cards and order it came with.
        Card {
            width: parent.width
            ListRow {
                width: parent.width
                iconPath: Icons.home
                title: qsTranslate("SettingsPage", "Home layout")
                description: page.homeResetUndo
                    ? qsTranslate("SettingsPage", "Every phone's Home is back to the default.")
                    : qsTranslate("SettingsPage", "Each phone's Home keeps the cards you arranged. Customize it from Home.")
                Row {
                    spacing: 8
                    Button {
                        visible: page.homeResetUndo
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Undo")
                        Accessible.name: qsTranslate("SettingsPage", "Undo resetting Home")
                        onClicked: {
                            Preferences.undoResetAllHomeLayouts()
                            page.homeResetUndo = false
                        }
                    }
                    Button {
                        visible: !page.homeResetUndo
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Reset Home on all devices")
                        onClicked: page.homeResetUndo = Preferences.resetAllHomeLayouts()
                    }
                }
            }
        }

        // #1019: a connected device's battery on its button.
        Card {
            width: parent.width
            ListRow {
                objectName: "battery-on-devices"
                width: parent.width
                iconPath: Icons.battery
                lightIcon: true
                title: qsTranslate("SettingsPage", "Battery on device buttons")
                newKey: "battery-on-devices"
                description: qsTranslate("SettingsPage", "Shows each connected device's battery in the sidebar and the device list.")
                Toggle {
                    objectName: "batteryOnDevicesToggle"
                    label: qsTranslate("SettingsPage", "Battery on device buttons")
                    checked: Preferences.batteryOnDevices
                    onToggled: (on) => Preferences.batteryOnDevices = on
                }
            }
        }

        // #1062: reorder the sidebar's page buttons or put them back.
        Card {
            width: parent.width
            ListRow {
                objectName: "railPagesRow"
                width: parent.width
                iconPath: Icons.listBullets
                lightIcon: true
                title: qsTranslate("SettingsPage", "Sidebar pages")
                description: qsTranslate("SettingsPage", "Drag page buttons in the sidebar to reorder them, or arrange and hide them here.")
                Row {
                    spacing: 8
                    Button {
                        objectName: "reorderRailPagesBtn"
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Edit pages")
                        onClicked: railPagesSheet.open()
                    }
                    Button {
                        objectName: "resetRailPagesBtn"
                        variant: "text"
                        size: "sm"
                        enabled: Preferences.railPagesCustom
                        text: qsTranslate("SettingsPage", "Reset order")
                        onClicked: Preferences.resetRailPages()
                    }
                }
            }
        }
    }
}
