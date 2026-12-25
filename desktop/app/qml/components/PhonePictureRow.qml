// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Settings › Appearance › Phone picture: what Home draws on the phone's
// screen. The theme's own look (the default), each phone's home-screen
// wallpaper, or one picture picked on this PC, cut to a phone's shape. With
// the wallpaper chosen, it says which phones can't show theirs and why.
Column {
    id: root

    readonly property string mode: Preferences.phonePicture === "wallpaper" || Preferences.phonePicture === "custom"
        ? Preferences.phonePicture : "theme"
    // Waiting for a picked picture to be cut to shape before choosing it.
    property bool pendingCustom: false
    // Each paired phone or tablet that shows no wallpaper, and why
    // (`[{ id, name, text }]`).
    readonly property var notes: {
        if (mode !== "wallpaper" || PhonePicture.revision < 0 || DeviceList.revision < 0)
            return []
        const out = []
        for (let i = 0; i < DeviceList.count; i++) {
            const kind = DeviceList.roleAt(i, "kind")
            const os = DeviceList.roleAt(i, "os")
            if (kind === "desktop" || kind === "laptop" || kind === "server"
                    || (kind === "unknown" && (os === "windows" || os === "macos" || os === "linux")))
                continue
            const id = DeviceList.deviceIdAt(i)
            const text = Iphone.is(id) ? qsTr("iPhone doesn't let apps read its wallpaper. A custom image works.")
                : root.reason(PhonePicture.status(id))
            if (text.length > 0)
                out.push({ id: id, name: DeviceList.deviceNameAt(i), text: text })
        }
        return out
    }
    // For tests.
    readonly property alias picker: filePicker
    readonly property alias choice: pictureChoice
    readonly property alias customPreview: customRow

    // Why a phone shows no wallpaper, from `PhonePicture.status`.
    function reason(status) {
        switch (status) {
        case "old": return qsTr("Needs NectarLink 0.1.7 on the phone.")
        case "pc_off": return qsTr("Turn on Photos for this phone here to show its wallpaper.")
        case "off": return qsTr("Photos is off for this PC on the phone.")
        case "access": return qsTr("Needs All files access on the phone (photos access before Android 13).")
        case "store": return qsTr("The Google Play version can't read the wallpaper. The GitHub and F-Droid versions can.")
        case "live": return qsTr("A live wallpaper keeps the theme's look.")
        case "none": return qsTr("The phone couldn't read its wallpaper.")
        case "waiting": return qsTr("Waiting for the phone.")
        case "offline": return qsTr("Shows once the phone connects.")
        default: return ""
        }
    }

    function choose(value) {
        if (value === "custom" && PhonePicture.custom.length === 0) {
            filePicker.open()
            return
        }
        if (PhonePicture.problem.length > 0)
            PhonePicture.clearProblem()
        Preferences.phonePicture = value
    }

    ListRow {
        id: pictureRow
        objectName: "phonePictureRow"
        width: parent.width
        iconPath: Icons.phone
        lightIcon: true
        title: qsTr("Phone picture")
        newKey: "phone-picture"
        description: PhonePicture.busy
            ? qsTr("Getting the picture ready.")
            : PhonePicture.problem === "too_big"
              ? qsTr("That picture is too big. Pick one under 64 MB.")
              : PhonePicture.problem === "unreadable"
                ? qsTr("That picture couldn't be read. Try a JPEG or PNG.")
                : root.mode === "wallpaper"
                  ? qsTr("Each phone's own wallpaper, sent only to this PC over your paired connection.")
                  : root.mode === "custom"
                    ? qsTr("A picture from this PC, cut to a phone's shape.")
                    : qsTr("The phone on Home in the theme's colors.")
        Segmented {
            id: pictureChoice
            maxWidth: pictureRow.width
            options: [
                { value: "theme", label: qsTr("Theme") },
                { value: "wallpaper", label: qsTr("Phone's wallpaper") },
                { value: "custom", label: PhonePicture.custom.length > 0 ? qsTr("Custom image") : qsTr("Custom image…") }
            ]
            value: root.mode
            onPicked: (value) => root.choose(value)
        }
    }

    // The custom picture, and a way to pick another.
    Item {
        id: customRow
        visible: root.mode === "custom" && PhonePicture.custom.length > 0
        width: parent.width
        height: visible ? 76 : 0

        RoundedImage {
            id: customThumb
            anchors.left: parent.left
            anchors.leftMargin: 16 + Theme.iconLg + 16
            anchors.verticalCenter: parent.verticalCenter
            width: 30
            height: 64
            radius: 6
            source: PhonePicture.custom
            fillMode: Image.PreserveAspectCrop
        }
        Button {
            anchors.left: customThumb.right
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            variant: "tonal"
            size: "sm"
            text: qsTr("Change image…")
            enabled: !PhonePicture.busy
            onClicked: filePicker.open()
        }
    }

    // Phones that can't show their wallpaper, and why.
    Column {
        id: notesColumn
        visible: root.notes.length > 0
        anchors.left: parent.left
        anchors.leftMargin: 16 + Theme.iconLg + 16
        width: parent.width - (16 + Theme.iconLg + 16) - 16
        bottomPadding: 12
        spacing: 4
        Repeater {
            model: root.notes
            delegate: Txt {
                required property var modelData
                width: notesColumn.width
                role: "caption"
                wrapMode: Text.Wrap
                color: Theme.surfaceContentVariant
                text: qsTr("%1: %2").arg(modelData.name).arg(modelData.text)
            }
        }
    }

    FilePicker {
        id: filePicker
        what: "phone_picture"
        title: qsTr("Choose a picture for the phone")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Pictures (*.jpg *.jpeg *.png *.webp *.bmp *.gif)"), qsTr("All files (*)")]
        onAccepted: {
            root.pendingCustom = PhonePicture.custom.length === 0
            PhonePicture.pickCustom(selectedFile.toString())
            if (!root.pendingCustom)
                Preferences.phonePicture = "custom"
        }
    }

    // A first picture is chosen once it's ready, not when it couldn't be.
    Connections {
        target: PhonePicture
        function onCustomChanged() {
            if (root.pendingCustom && PhonePicture.custom.length > 0) {
                root.pendingCustom = false
                Preferences.phonePicture = "custom"
            }
        }
        function onProblemChanged() {
            if (PhonePicture.problem.length > 0)
                root.pendingCustom = false
        }
    }
}
