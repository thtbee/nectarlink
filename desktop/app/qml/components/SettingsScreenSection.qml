// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Screen: mirroring, app windows and sharing this PC.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property Component screenExtra

    settingsSection: "screen"
    iconPath: page.category("screen").icon
    title: page.sectionTitle("screen")
    subtitle: page.category("screen").subtitle
    groupLabel: page.groupLabelFor("screen")
    onePage: page.onePage
    shown: page.sectionShown("screen")
    isNew: page.newSections.indexOf("screen") >= 0
    chipKind: page.statusOf("screen").kind
    chipText: page.statusOf("screen").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("screen")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            rows: page.featureRows.screen
            extra: screenExtra
            extraKinds: ["phone", "tablet"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                Txt { text: qsTranslate("SettingsPage", "Phone screen on this PC"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.mirror
                    title: qsTranslate("SettingsPage", "Mirror quality")
                    description: Preferences.mirrorQuality === "sharper"
                        ? qsTranslate("SettingsPage", "The phone's full resolution. Uses more of its battery, and needs good Wi-Fi or USB and a GPU on this PC.")
                        : Preferences.mirrorQuality === "smoother"
                        ? qsTranslate("SettingsPage", "A softer picture that holds up better on weak Wi-Fi.")
                        : Preferences.mirrorQuality === "adaptive"
                        ? qsTranslate("SettingsPage", "Lowers the picture quality while this PC can't keep up.")
                        : qsTranslate("SettingsPage", "Applies the next time you open a window.")
                    Segmented {
                        options: [
                            { value: "balanced", label: qsTranslate("SettingsPage", "Balanced") },
                            { value: "sharper", label: qsTranslate("SettingsPage", "Sharper") },
                            { value: "smoother", label: qsTranslate("SettingsPage", "Smoother") },
                            { value: "adaptive", label: qsTranslate("SettingsPage", "Adaptive") }
                        ]
                        value: Preferences.mirrorQuality
                        onPicked: (value) => Preferences.mirrorQuality = value
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.bolt
                    title: qsTranslate("SettingsPage", "Frame rate")
                    newKey: "frame-rate"
                    description: Preferences.mirrorFps > 60
                        ? qsTranslate("SettingsPage", "Smoother motion where the phone's screen refreshes that fast. Uses more battery, Wi-Fi and PC.")
                        : Preferences.mirrorFps < 60
                        ? qsTranslate("SettingsPage", "Half the frames: easier on the phone's battery and weak Wi-Fi.")
                        : qsTranslate("SettingsPage", "Applies the next time you open a window.")
                    Segmented {
                        options: [
                            { value: "30", label: "30" },
                            { value: "60", label: "60" },
                            { value: "90", label: "90" },
                            { value: "120", label: "120" }
                        ]
                        value: String(Preferences.mirrorFps)
                        onPicked: (value) => Preferences.mirrorFps = parseInt(value)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.keyboard
                    title: qsTranslate("SettingsPage", "Enter sends messages")
                    description: Format.withKeys(qsTranslate("SettingsPage", "Shift+Enter or Ctrl+Enter makes a new line. Needs Assist on the phone."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Enter sends messages")
                        checked: Preferences.enterSends
                        onToggled: (on) => Preferences.enterSends = on
                    }
                }

                Divider { width: parent.width }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.settingsPointer
                    title: qsTranslate("SettingsPage", "Right-click is a long press")
                    description: qsTranslate("SettingsPage", "For menus and selecting. Esc is Back. Shift+click is a long press either way.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Right-click is a long press")
                        checked: Preferences.rightClickLongPress
                        onToggled: (on) => Preferences.rightClickLongPress = on
                    }
                }

                Divider { width: parent.width }

                // #1856. Touch stays the default: every app knows a finger.
                ListRow {
                    objectName: "mirrorMouseRow"
                    // The phones that are here and take only taps, whatever this says.
                    readonly property string tapsOnly: {
                        AppController.capsRevision
                        if (!Preferences.mirrorMouse || !settingsLogic)
                            return ""
                        return settingsLogic.devices.filter((d) => d.online && d.role !== "pc" && !Mirror.takesMouse(d.id))
                            .map((d) => d.name).join(", ")
                    }
                    width: parent.width
                    iconPath: StrokeIcons.settingsPointer
                    title: qsTranslate("SettingsPage", "Real mouse in apps")
                    newKey: "mirror-mouse"
                    description: qsTranslate("SettingsPage", "Apps get hover, right-click, middle-click and the wheel. Esc is Back. Needs Elevated on the phone.")
                    reason: tapsOnly.length > 0
                        ? qsTranslate("SettingsPage", "Still a finger on %1: it needs Elevated and NectarLink 0.1.9.").arg(tapsOnly) : ""
                    Toggle {
                        label: qsTranslate("SettingsPage", "Real mouse in apps")
                        checked: Preferences.mirrorMouse
                        onToggled: (on) => Preferences.mirrorMouse = on
                    }
                }

                Divider { width: parent.width }

                // Only with a phone here that says it can, or to turn it off again.
                ListRow {
                    id: phoneDesktopRow
                    objectName: "phoneDesktopRow"
                    readonly property bool offered: {
                        AppController.capsRevision
                        return !!settingsLogic && settingsLogic.devices.some((d) => d.online && d.role !== "pc" && Mirror.offersDesktop(d.id))
                    }
                    visible: offered || Preferences.phoneDesktop
                    width: parent.width
                    iconPath: StrokeIcons.desktop
                    title: qsTranslate("SettingsPage", "Phone's desktop in a window")
                    newKey: "phone-desktop"
                    description: qsTranslate("SettingsPage", "A button on Apps opens the phone's own desktop, such as Samsung DeX. Still a trial: it may not come up on every phone.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Phone's desktop in a window")
                        checked: Preferences.phoneDesktop
                        onToggled: (on) => Preferences.phoneDesktop = on
                    }
                }

                Divider { width: parent.width; visible: phoneDesktopRow.visible }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.eyeOff
                    title: qsTranslate("SettingsPage", "Toolbar in mirroring and app windows")
                    description: Format.withKeys(qsTranslate("SettingsPage", "Shows when the pointer is near the top of the window. Off, Ctrl+Shift+T in a window shows it again."))
                    Toggle {
                        label: qsTranslate("SettingsPage", "Toolbar in mirroring and app windows")
                        checked: !Preferences.hideMirrorToolbar
                        onToggled: (on) => Preferences.hideMirrorToolbar = !on
                    }
                }
                // #729: a row, a side bar, or a compact row with More.
                ListRow {
                    id: toolbarLayoutRow
                    width: parent.width
                    visible: !Preferences.hideMirrorToolbar
                    iconPath: StrokeIcons.more
                    title: qsTranslate("SettingsPage", "Toolbar layout")
                    newKey: "toolbar-layout"
                    description: qsTranslate("SettingsPage", "Side bar shows every button. The other two keep some behind More.")
                    Segmented {
                        maxWidth: toolbarLayoutRow.width
                        options: [
                            { value: "top", label: qsTranslate("SettingsPage", "Top bar") },
                            { value: "side", label: qsTranslate("SettingsPage", "Side bar") },
                            { value: "compact", label: qsTranslate("SettingsPage", "Compact") }
                        ]
                        value: Preferences.mirrorToolbarLayout === "side" || Preferences.mirrorToolbarLayout === "compact"
                            ? Preferences.mirrorToolbarLayout : "top"
                        onPicked: (val) => Preferences.mirrorToolbarLayout = val
                    }
                }
                ListRow {
                    width: parent.width
                    visible: !Preferences.hideMirrorToolbar
                    iconPath: StrokeIcons.window
                    title: qsTranslate("SettingsPage", "Toolbar beside the picture")
                    newKey: "toolbar-beside"
                    description: qsTranslate("SettingsPage", "The window grows to make room.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Toolbar beside the picture")
                        checked: Preferences.mirrorToolbarOutside
                        onToggled: (on) => Preferences.mirrorToolbarOutside = on
                    }
                }
            }
        }

        Card {
            width: parent.width
            // Exclude the whole card from search on Mac. A row also inherits
            // visibility from the folded section, so it cannot drive its card.
            readonly property bool platformExcluded: page.onMac
            visible: !platformExcluded
            Column {
                width: parent.width
                Txt { text: qsTranslate("SettingsPage", "This PC's screen on your phones"); role: "label"; muted: true; bottomPadding: 4 }
                ListRow {
                    id: pcScreenResolutionRow
                    width: parent.width
                    iconPath: Icons.desktop
                    title: qsTranslate("SettingsPage", "Resolution")
                    description: qsTranslate("SettingsPage", "Applies the next time you share.")
                    Segmented {
                        maxWidth: pcScreenResolutionRow.width
                        options: [
                            { value: "0", label: qsTranslate("SettingsPage", "Follow phone") },
                            { value: "480", label: "480p" },
                            { value: "720", label: "720p" },
                            { value: "1080", label: "1080p" },
                            { value: "1440", label: "1440p" }
                        ]
                        value: String(Preferences.pcScreenResolution)
                        onPicked: (value) => Preferences.pcScreenResolution = Number(value)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    id: pcScreenFpsRow
                    // Its title is the mirroring one's too, so links and search need a name.
                    objectName: "pc-screen-frame-rate"
                    width: parent.width
                    iconPath: Icons.bolt
                    title: qsTranslate("SettingsPage", "Frame rate")
                    Segmented {
                        maxWidth: pcScreenFpsRow.width
                        options: [
                            { value: "0", label: qsTranslate("SettingsPage", "Follow phone") },
                            { value: "15", label: "15" },
                            { value: "30", label: "30" },
                            { value: "60", label: "60" },
                            { value: "90", label: "90" }
                        ]
                        value: String(Preferences.pcScreenFps)
                        onPicked: (value) => Preferences.pcScreenFps = Number(value)
                    }
                }
                Divider { width: parent.width; visible: screensAgainRow.visible }
                // Linux with Wayland: the system's dialog comes once, and a monitor added
                // later isn't in what was chosen there.
                ListRow {
                    id: screensAgainRow
                    objectName: "screensAgainRow"
                    readonly property bool platformExcluded: !Prompts.screensAsked
                    visible: !platformExcluded
                    width: parent.width
                    iconPath: StrokeIcons.settingsScreen
                    title: qsTranslate("SettingsPage", "Choose the shared screens again")
                    description: Prompts.screensChosen
                        ? qsTranslate("SettingsPage", "Your system remembers the screens you chose. For a new monitor, let it ask again.")
                        : Prompts.pcMirrorActive && !Prompts.pcMirrorCamera
                        ? qsTranslate("SettingsPage", "Your system asks the next time a device looks at this PC. What's shared now goes on.")
                        : qsTranslate("SettingsPage", "Your system asks the next time a device looks at this PC.")
                    property string searchKeywords: "Wayland"
                    Button {
                        objectName: "screensAgainButton"
                        enabled: Prompts.screensChosen
                        variant: "tonal"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Ask again")
                        onClicked: Prompts.forgetScreens()
                    }
                }
                Divider { width: parent.width; visible: extraMonitorRow.visible }
                // #1808: one that a virtual display driver makes, shown on another PC.
                ListRow {
                    id: extraMonitorRow
                    objectName: "extraMonitorRow"
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded
                    width: parent.width
                    iconPath: StrokeIcons.window
                    title: qsTranslate("SettingsPage", "Turn off the extra monitor when it isn't used")
                    description: qsTranslate("SettingsPage", "30 seconds after another PC stops showing it. It's back in its place when that PC shows it again.")
                    property string searchKeywords: qsTranslate("SettingsPage", "virtual monitor")
                    newKey: "extra-monitor"
                    Toggle {
                        objectName: "extraMonitorToggle"
                        label: qsTranslate("SettingsPage", "Turn off the extra monitor when it isn't used")
                        checked: Preferences.extraMonitorFollows
                        onToggled: (on) => Preferences.extraMonitorFollows = on
                    }
                }
            }
        }
    }
}
