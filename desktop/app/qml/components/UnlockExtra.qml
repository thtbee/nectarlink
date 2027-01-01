// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Lock, unlock and wake, under a phone's switches (#36): Unlock
// this PC with the phone and its setup, or one quiet line saying why this
// phone can't unlock this PC. FeatureDeviceCards loads it as the card's
// extra: its parent is the card's Loader. Its strings stay in Settings'
// context, where they were written.
Column {
    id: deviceCard
    property var logic
    // The row's description while nothing stands in the way.
    property string unlockDescription
    readonly property string deviceId: parent && parent.deviceId !== undefined ? parent.deviceId : ""
    readonly property string deviceName: parent && parent.deviceName !== undefined ? parent.deviceName : ""
    readonly property string role: parent && parent.role !== undefined ? parent.role : ""
    readonly property bool online: parent && parent.online !== undefined ? parent.online : false
    readonly property var toggles: AppController.capsRevision >= 0 && AppController.togglesRevision >= 0
                                   ? AppController.deviceToggles(deviceId) : []
    readonly property var unlockItem: toggles.find(t => t.name === "unlock")
    // From the toggle list, never from the row's own `visible`: that reads
    // false while anything above it is hidden (a folded section), and this
    // Column bound to it then stayed hidden for good. The row never came
    // back, and its height stayed in the card as a blank gap.
    readonly property bool offered: (Qt.platform.os === "windows" || Qt.platform.os === "linux")
                                    && unlockItem !== undefined
    // Why it isn't offered: "phone", "linux_setup" or "platform" ("" while
    // offered, or before the device is known).
    readonly property string unavailable: offered || deviceId.length === 0 ? ""
        : (AppController.capsRevision >= 0 ? AppController.unlockUnavailable(deviceId) : "")
    readonly property string unavailableText: {
        switch (unavailable) {
        case "phone":
            if (block !== null && block.iphone)
                return block.text
            if (Iphone.is(deviceId))
                return qsTranslate("SettingsPage", "%1 can't unlock this PC: turn on Face ID or Touch ID on it first.").arg(deviceName)
            return qsTranslate("SettingsPage", "%1 can't unlock this PC: it needs Android 11 or later and a fingerprint that Android counts as strong, set up on the phone.").arg(deviceName)
        case "linux_setup":
            return qsTranslate("SettingsPage", "%1 can't unlock this PC yet: the screen-lock part isn't set up here. The Linux phone unlock guide has the steps.").arg(deviceName)
        case "platform":
            return qsTranslate("SettingsPage", "Unlocking with the phone works on Windows and Linux PCs.")
        }
        return ""
    }
    // What the phone hasn't allowed yet, from the matrix.
    readonly property var block: logic ? logic.blocker(deviceId, deviceName, "device.unlock") : null
    readonly property bool blocked: block !== null && block.blocked && block.kind !== "update"
    width: parent ? parent.width : 0

    // Every child shows by data, so with nothing to say the Column is
    // 0 high and the card ends under its switches.
    Glides {}
    Divider {
        visible: deviceCard.offered || deviceCard.unavailableText.length > 0
        width: parent.width
    }
    // The core offers this for phones with compatible biometric keys.
    ListRow {
        id: unlockRow
        readonly property bool platformExcluded: Qt.platform.os === "osx"
        objectName: "unlockRow"
        readonly property var item: deviceCard.unlockItem
        // Windows loads the sign-in part only from Program Files (#783).
        readonly property bool needsProgramFiles: Qt.platform.os === "windows" && AppController.unlockNeedsProgramFiles()
        width: parent.width
        visible: deviceCard.offered
        iconPath: StrokeIcons.lock
        title: qsTranslate("SettingsPage", "Unlock this PC with the phone")
        newKey: "unlock-pc"
        dimmed: deviceCard.blocked
        reason: !deviceCard.blocked ? ""
            : deviceCard.logic.wasAsked(deviceCard.deviceId, deviceCard.block.ask) ? qsTranslate("SettingsPage", "Sent. Finish on %1.").arg(deviceCard.deviceName)
            : deviceCard.block.text
        description: needsProgramFiles && Updater.onlyMe
                                       ? qsTranslate("SettingsPage", "Needs NectarLink installed for everyone on this PC. Your settings and pairings stay.")
                                       : needsProgramFiles ? qsTranslate("SettingsPage", "Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
                                       : deviceCard.unlockDescription
        Row {
            spacing: 8
            Button {
                readonly property string what: deviceCard.block ? deviceCard.block.ask : ""
                visible: deviceCard.blocked && what.length > 0 && deviceCard.online
                         && Boolean(deviceCard.logic.permissionsOf(deviceCard.deviceId).canAsk)
                         && !deviceCard.logic.wasAsked(deviceCard.deviceId, what)
                anchors.verticalCenter: parent.verticalCenter
                variant: "text"
                size: "sm"
                text: deviceCard.logic ? deviceCard.logic.askLabel(deviceCard.role) : ""
                onClicked: deviceCard.logic.ask(deviceCard.deviceId, what)
            }
            Button {
                objectName: "unlockForEveryone"
                visible: unlockRow.needsProgramFiles && Updater.onlyMe
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                enabled: !Updater.updateBusy
                text: qsTranslate("SettingsPage", "Install for everyone…")
                onClicked: Updater.installForEveryone()
            }
            Toggle {
                id: unlockToggle
                objectName: "unlockToggle"
                anchors.verticalCenter: parent.verticalCenter
                label: qsTranslate("SettingsPage", "Unlock this PC with the phone")
                Accessible.description: unlockRow.reason
                // Still turns off if it was on.
                enabled: (!unlockRow.needsProgramFiles && !deviceCard.blocked) || checked
                checked: unlockRow.item !== undefined && unlockRow.item.on
                onToggled: (on) => AppController.setDeviceToggle(deviceCard.deviceId, "unlock", on)
                Connections {
                    target: AppController
                    function onDeviceToggleFailed(device, name, reason) {
                        if (device === deviceCard.deviceId && name === "unlock")
                            unlockToggle.reject(reason)
                    }
                }
            }
        }
    }
    // Why the row isn't here, in one line, so it's clear what to do.
    Txt {
        id: unavailableLine
        objectName: "unlockUnavailable"
        visible: !deviceCard.offered && text.length > 0
        width: parent.width
        topPadding: 12
        bottomPadding: 4
        wrapMode: Text.WordWrap
        role: "bodySmall"
        muted: true
        text: deviceCard.unavailableText
    }
    // Unlock with phone (#36): set up with the Windows password once the switch is on.
    Column {
        id: unlockSetup
        objectName: "unlockSetup"
        readonly property bool switchOn: deviceCard.offered && Boolean(deviceCard.unlockItem.on)
        property int resultRevision: 0
        readonly property bool done: switchOn && AppController.togglesRevision >= 0 && resultRevision >= 0
            && AppController.unlockSetUp(deviceCard.deviceId)
        property bool busy: false
        property string message: ""
        property bool failed: false
        visible: Qt.platform.os === "windows" && switchOn
        width: parent.width
        // Lined up with the row's text above (icon 20 + 14).
        leftPadding: 34
        bottomPadding: 8
        spacing: 8
        Glides {}
        Connections {
            target: AppController
            function onUnlockResult(device, result) {
                if (device !== deviceCard.deviceId)
                    return
                unlockSetup.busy = false
                unlockPassword.text = ""
                const messages = {
                    done: qsTranslate("SettingsPage", "Done. On the lock screen, pick Unlock with phone, then confirm on the phone."),
                    wrong_password: qsTranslate("SettingsPage", "Windows didn't accept that. Use your account password, not your PIN."),
                    declined: qsTranslate("SettingsPage", "Not confirmed on the phone."),
                    phone_away: qsTranslate("SettingsPage", "The phone isn't connected on this network."),
                    phone_cant: qsTranslate("SettingsPage", "Turn on Unlock this PC with your fingerprint for this PC on the phone too."),
                    no_biometric: qsTranslate("SettingsPage", "The phone can't do this: it needs Android 11 or later and a fingerprint that Android counts as strong."),
                    failed: qsTranslate("SettingsPage", "Couldn't set it up. Try again."),
                    registered: "",
                    register_failed: qsTranslate("SettingsPage", "Windows didn't allow it. Turn it off and on to try again."),
                    needs_program_files: qsTranslate("SettingsPage", "Windows only loads this from Program Files. Reinstall NectarLink there, then turn this off and on.")
                }
                unlockSetup.message = messages[result] !== undefined ? messages[result] : ""
                unlockSetup.failed = result !== "done"
                if (unlockSetup.message.length > 0)
                    unlockMessage.Accessible.announce(unlockSetup.message)
                unlockSetup.resultRevision++
            }
        }
        Txt {
            id: accountHelp
            width: parent.width - unlockSetup.leftPadding
            wrapMode: Text.WordWrap
            role: "bodySmall"
            muted: true
            text: unlockSetup.done
                ? qsTranslate("SettingsPage", "Set up for this Windows account. Type the password again here if you change it.")
                : qsTranslate("SettingsPage", "Type the password of your Microsoft account or of this PC's Windows account, not your PIN. Accounts without a password can't use this. It's kept encrypted, and only your phone has the key.")
        }
        Row {
            spacing: 8
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: 220
                height: 32
                radius: Theme.radiusSm
                color: Theme.surfaceContainerHighest
                border.width: unlockPassword.activeFocus ? 2 : 1
                border.color: unlockPassword.activeFocus ? Theme.primary : Theme.outlineVariant
                Field {
                    id: unlockPassword
                    objectName: "unlockPassword"
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    verticalAlignment: TextInput.AlignVCenter
                    font.pixelSize: Theme.textPx(12)
                    echoMode: TextInput.Password
                    passwordCharacter: "•"
                    enabled: !unlockSetup.busy
                    Accessible.name: qsTranslate("SettingsPage", "Account password")
                    Accessible.description: accountHelp.text
                    onAccepted: if (unlockSetUpButton.enabled) unlockSetUpButton.clicked()
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(unlockPassword) && !unlockPassword.activeFocus
                        role: "bodySmall"
                        muted: true
                        text: qsTranslate("SettingsPage", "Account password")
                    }
                }
            }
            Button {
                id: unlockSetUpButton
                objectName: "unlockSetUpButton"
                size: "sm"
                text: unlockSetup.busy ? qsTranslate("SettingsPage", "Confirm on the phone…") : (unlockSetup.done ? qsTranslate("SettingsPage", "Update") : qsTranslate("SettingsPage", "Set up"))
                enabled: !unlockSetup.busy && unlockPassword.text.length > 0
                onClicked: {
                    unlockSetup.busy = true
                    unlockSetup.message = ""
                    AppController.setUpUnlock(deviceCard.deviceId, unlockPassword.text)
                }
            }
        }
        Txt {
            id: unlockMessage
            visible: unlockSetup.message.length > 0
            width: parent.width - unlockSetup.leftPadding
            wrapMode: Text.WordWrap
            role: "bodySmall"
            color: unlockSetup.failed ? Theme.error : Theme.surfaceContent
            text: unlockSetup.message
        }
    }
}
