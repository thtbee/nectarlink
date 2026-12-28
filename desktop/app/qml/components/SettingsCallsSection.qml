// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Calls: answer and place calls on this PC.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand callMicSheet
    required property OnDemand callSpeakerSheet
    required property OnDemand callAudioTestSheet

    settingsSection: "calls"
    iconPath: page.category("calls").icon
    title: page.sectionTitle("calls")
    subtitle: page.category("calls").subtitle
    groupLabel: page.groupLabelFor("calls")
    onePage: page.onePage
    shown: page.sectionShown("calls")
    isNew: page.newSections.indexOf("calls") >= 0
    chipKind: page.statusOf("calls").kind
    chipText: page.statusOf("calls").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("calls")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.calls
            uses: ["phone", "contacts"]
            onOpenPermissions: page.showSection("permissions")
        }

        // What this PC's media does during a call (#1090).
        Card {
            width: parent.width
            CallMediaRows { width: parent.width }
        }

        // Calls through this PC (call.audio): what a phone call uses here.
        Card {
            readonly property bool platformExcluded: Qt.platform.os !== "windows" && !page.onMac
            visible: !platformExcluded
            width: parent.width
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTranslate("SettingsPage", "Calls through this PC"); role: "label"; muted: true }
                ListRow {
                    id: callMicRow
                    width: parent.width
                    iconPath: StrokeIcons.mic
                    title: qsTranslate("SettingsPage", "Microphone for calls")
                    readonly property var mics: { try { return JSON.parse(PhoneCall.callMics) } catch (e) { return [] } }
                    readonly property string micName: {
                        const mic = mics.find(m => m.id === PhoneCall.callMic)
                        return mic ? mic.name : (Qt.platform.os === "windows" ? qsTranslate("SettingsPage", "Windows default") : qsTranslate("SettingsPage", "System default"))
                    }
                    description: qsTranslate("SettingsPage", "Talking through this PC on a call records %1.").arg(micName)
                    // Listed (on a worker) each time Calls shows, not
                    // whenever Settings is built.
                    readonly property bool listWanted: page.active && page.sectionShown("calls")
                    onListWantedChanged: if (listWanted) PhoneCall.refreshCallMics()
                    Component.onCompleted: if (listWanted) PhoneCall.refreshCallMics()
                    Button {
                        variant: "outline"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Microphone")
                        onClicked: {
                            PhoneCall.refreshCallMics()
                            callMicSheet.open()
                        }
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    id: callSpeakerRow
                    objectName: "callSpeakerRow"
                    width: parent.width
                    iconPath: StrokeIcons.speaker
                    title: qsTranslate("SettingsPage", "Speaker for calls")
                    readonly property var speakers: { try { return JSON.parse(PhoneCall.callSpeakers) } catch (e) { return [] } }
                    readonly property string speakerName: {
                        if (PhoneCall.callSpeaker.length > 0 && PhoneCall.callSpeaker === PhoneCall.callsDevice)
                            return qsTranslate("SettingsPage", "Windows' device for calls")
                        const speaker = speakers.find(s => s.id === PhoneCall.callSpeaker)
                        return speaker ? speaker.name : qsTranslate("SettingsPage", "System default")
                    }
                    description: PhoneCall.callSpeakerMissing
                        ? qsTranslate("Calls", "Your headset isn't there. Plug it in, or choose another speaker for calls.")
                        : qsTranslate("SettingsPage", "Talking through this PC on a call plays on %1.").arg(speakerName)
                    readonly property bool listWanted: page.active && page.sectionShown("calls")
                    onListWantedChanged: if (listWanted) PhoneCall.refreshCallSpeakers()
                    Component.onCompleted: if (listWanted) PhoneCall.refreshCallSpeakers()
                    Button {
                        variant: "outline"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Speaker")
                        onClicked: {
                            PhoneCall.refreshCallSpeakers()
                            callSpeakerSheet.open()
                        }
                    }
                }
                Divider { width: parent.width; visible: PhoneCall.callAudioTestAvailable }
                ListRow {
                    visible: PhoneCall.callAudioTestAvailable
                    width: parent.width
                    iconPath: StrokeIcons.call
                    title: qsTranslate("SettingsPage", "Test call audio")
                    description: qsTranslate("SettingsPage", "Speak into this PC's microphone and hear it come back through your phone, with the levels and numbers a call would use. Works without a call.")
                    Button {
                        variant: "outline"
                        size: "sm"
                        text: qsTranslate("SettingsPage", "Test")
                        onClicked: callAudioTestSheet.open()
                    }
                }
            }
        }
        // The Mac's own contacts, next to the phone's (which are asked of the phone as needed).
        Card {
            readonly property bool platformExcluded: !page.onMac
            visible: !platformExcluded
            width: parent.width
            Column {
                width: parent.width
                spacing: 6
                Txt { text: qsTranslate("SettingsPage", "Contacts"); role: "label"; muted: true }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.person
                    title: qsTranslate("SettingsPage", "Also use the Mac's Contacts")
                    description: qsTranslate("SettingsPage", "The phone's contacts are always used, as they are on the phone. This adds the people only this Mac knows, for names and pictures on calls and messages and for new-message suggestions. macOS asks once.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Also use the Mac's Contacts")
                        checked: Preferences.localContactsSystem
                        onToggled: (on) => Preferences.localContactsSystem = on
                    }
                }
            }
        }
    }
}
