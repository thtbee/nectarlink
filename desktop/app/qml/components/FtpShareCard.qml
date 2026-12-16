// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Share chosen PC folders over LAN FTPS/FTP for third-party Android file
// managers (#1362). Off by default, read-only per folder by default, with
// per-session random credentials and Explicit FTPS required by default.
Card {
    id: card
    objectName: "ftpShareCard"

    readonly property var ftp: {
        try { return JSON.parse(FtpShare.state) } catch (e) { return ({ running: false, folders: [] }) }
    }
    readonly property bool running: ftp.running === true
    readonly property bool starting: ftp.starting === true
    readonly property var folders: ftp.folders || []
    readonly property var urls: ftp.urls || []
    readonly property bool requireTls: ftp.requireTls !== false
    readonly property bool onlyPairedIps: ftp.onlyPairedIps !== false
    readonly property string certFingerprintFormatted: ftp.certFingerprintFormatted || ""
    readonly property string problem: ftp.problem || ""
    readonly property string endedReason: ftp.endedReason || ""

    FolderDialog {
        id: folderPicker
        title: qsTr("Choose a folder to share over FTP")
        onAccepted: {
            const picked = selectedFolder.toString()
            FtpShare.addFolder(picked.length > 0 ? picked : currentFolder.toString())
        }
    }

    Column {
        width: parent.width
        spacing: 0

        Txt {
            text: qsTr("Third-party file managers (FTP)")
            role: "label"
            muted: true
            bottomPadding: 4
        }

        ListRow {
            objectName: "ftpShareToggleRow"
            width: parent.width
            iconPath: StrokeIcons.folder
            title: qsTr("Share folders over FTP")
            description: card.running
                ? (card.requireTls
                    ? qsTr("Running over encrypted FTPS on your local network. Stops after 30 minutes of inactivity or when NectarLink quits.")
                    : qsTr("Running over plain FTP on your local network. Stops after 30 minutes of inactivity or when NectarLink quits."))
                : qsTr("Let Android file managers such as MiXplorer, Solid Explorer or CX File Explorer open chosen folders on your local network.")
            Toggle {
                objectName: "ftpShareToggle"
                label: qsTr("Share folders over FTP")
                confirmTimeout: 0
                enabled: !card.starting
                checked: card.running || card.starting
                onToggled: (on) => {
                    if (on) FtpShare.start()
                    else FtpShare.stop()
                }
            }
        }

        Txt {
            objectName: "ftpShareProblem"
            width: parent.width
            visible: !card.running && (card.problem.length > 0 || card.endedReason === "idle")
            topPadding: 4
            bottomPadding: 8
            role: "bodySmall"
            color: card.problem.length > 0 ? Theme.error : Theme.surfaceContentVariant
            wrapMode: Text.Wrap
            text: card.problem === "noFolders"
                ? qsTr("Add at least one folder below before turning FTP sharing on.")
                : card.problem === "noNetwork"
                ? qsTr("Connect this PC to a local network first.")
                : card.problem === "other"
                ? qsTr("Couldn't start the FTP server on this PC.")
                : qsTr("Stopped automatically after 30 minutes of inactivity.")
        }

        Divider { width: parent.width }

        // ---- Shared folders list ----
        Item {
            width: parent.width
            height: Math.max(foldersHeader.height, addFolderBtn.height) + 16

            Column {
                id: foldersHeader
                anchors.left: parent.left
                anchors.right: addFolderBtn.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                Txt {
                    width: parent.width
                    role: "body"
                    text: qsTr("Shared folders")
                }
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    text: qsTr("Folders are read-only by default. Allow editing only for folders you want a phone file manager to write to.")
                }
            }

            Button {
                id: addFolderBtn
                objectName: "ftpAddFolderButton"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                text: qsTr("Add folder")
                onClicked: folderPicker.open()
            }
        }

        Txt {
            objectName: "ftpNoFoldersHint"
            width: parent.width
            visible: card.folders.length === 0
            bottomPadding: 10
            role: "bodySmall"
            muted: true
            text: qsTr("No folders shared yet.")
        }

        Repeater {
            model: card.folders
            delegate: Column {
                required property var modelData
                width: parent.width
                spacing: 0

                Divider { width: parent.width }

                Item {
                    objectName: "ftpFolderRow"
                    width: parent.width
                    height: Math.max(folderInfo.height, folderControls.height) + 14

                    Column {
                        id: folderInfo
                        anchors.left: parent.left
                        anchors.right: folderControls.left
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        Txt {
                            width: parent.width
                            role: "body"
                            elide: Text.ElideRight
                            text: modelData.name || ""
                        }
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            elide: Text.ElideMiddle
                            text: modelData.path || ""
                        }
                    }

                    Row {
                        id: folderControls
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 10

                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            muted: true
                            text: modelData.writable ? qsTr("Can edit") : qsTr("Read-only")
                        }
                        Toggle {
                            objectName: "ftpFolderWritableToggle"
                            anchors.verticalCenter: parent.verticalCenter
                            label: qsTr("Allow editing %1").arg(modelData.name || "")
                            checked: modelData.writable === true
                            onToggled: (on) => FtpShare.setFolderWritable(modelData.index, on)
                        }
                        Button {
                            objectName: "ftpRemoveFolderButton"
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "text"
                            size: "sm"
                            text: qsTr("Remove")
                            onClicked: FtpShare.removeFolder(modelData.index)
                        }
                    }
                }
            }
        }

        Divider { width: parent.width }

        // ---- Security options ----
        ListRow {
            objectName: "ftpRequireTlsRow"
            width: parent.width
            iconPath: StrokeIcons.lock
            title: qsTr("Require encryption (FTPS)")
            description: qsTr("Encrypts the password and files with explicit TLS. Turn off only for file managers that don't support FTPS.")
            Toggle {
                objectName: "ftpRequireTlsToggle"
                label: qsTr("Require encryption (FTPS)")
                checked: card.requireTls
                onToggled: (on) => FtpShare.setRequireTls(on)
            }
        }

        Txt {
            objectName: "ftpPlainWarning"
            width: parent.width
            visible: !card.requireTls
            bottomPadding: 8
            role: "bodySmall"
            color: Theme.error
            wrapMode: Text.Wrap
            text: qsTr("Plain FTP sends your password and files without encryption on your local network. Use it only on a network you trust.")
        }

        Divider { width: parent.width }

        ListRow {
            objectName: "ftpOnlyPairedRow"
            width: parent.width
            iconPath: StrokeIcons.phone
            title: qsTr("Only allow paired phones")
            description: qsTr("Accept connections only from paired phones' current addresses on this network.")
            Toggle {
                objectName: "ftpOnlyPairedToggle"
                label: qsTr("Only allow paired phones")
                checked: card.onlyPairedIps
                onToggled: (on) => FtpShare.setOnlyPairedIps(on)
            }
        }

        // ---- Live connection details & QR code ----
        Column {
            objectName: "ftpLiveDetails"
            width: parent.width
            visible: card.running
            spacing: 10
            topPadding: 10

            Divider { width: parent.width }

            Item {
                width: parent.width
                height: Math.max(ftpQr.height, detailsCol.height)

                QrCode {
                    id: ftpQr
                    anchors.left: parent.left
                    width: 148
                    height: 148
                    path: card.ftp.qrPath || ""
                    modules: card.ftp.qrSize || 21
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("QR code for the FTP address")
                }

                Column {
                    id: detailsCol
                    anchors.left: ftpQr.right
                    anchors.leftMargin: 16
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6

                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.Wrap
                        text: qsTr("Per-session credentials. You can also view and copy them in NectarLink on a paired phone under PC files.")
                    }

                    Txt {
                        objectName: "ftpAddressLine"
                        width: parent.width
                        role: "code"
                        wrapMode: Text.WrapAnywhere
                        text: qsTr("Address: %1:%2").arg(card.ftp.host || "").arg(card.ftp.port || 0)
                    }
                    Txt {
                        objectName: "ftpUsernameLine"
                        width: parent.width
                        role: "code"
                        wrapMode: Text.WrapAnywhere
                        text: qsTr("Username: %1").arg(card.ftp.username || "")
                    }
                    Txt {
                        objectName: "ftpPasswordLine"
                        width: parent.width
                        role: "code"
                        wrapMode: Text.WrapAnywhere
                        text: qsTr("Password: %1").arg(card.ftp.password || "")
                    }
                    Txt {
                        objectName: "ftpFingerprintLine"
                        width: parent.width
                        visible: card.requireTls && card.certFingerprintFormatted.length > 0
                        role: "code"
                        wrapMode: Text.WrapAnywhere
                        text: qsTr("Certificate SHA-256: %1").arg(card.certFingerprintFormatted)
                    }
                    Txt {
                        objectName: "ftpFingerprintHint"
                        width: parent.width
                        visible: card.requireTls && card.certFingerprintFormatted.length > 0
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.Wrap
                        text: qsTr("Confirm this fingerprint matches when your file manager asks to trust the certificate.")
                    }
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.Wrap
                        text: qsTr("Passive ports %1 to %2. Active connections: %3.")
                            .arg(card.ftp.passiveStart || 53330)
                            .arg(card.ftp.passiveEnd || 53345)
                            .arg(card.ftp.activeConnections || 0)
                    }

                    Flow {
                        width: parent.width
                        spacing: 8

                        Button {
                            objectName: "ftpCopyUrlButton"
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.copy
                            text: qsTr("Copy link")
                            onClicked: AppController.copySecret(card.ftp.url || "")
                        }
                        Button {
                            objectName: "ftpCopyPasswordButton"
                            variant: "tonal"
                            size: "sm"
                            text: qsTr("Copy password")
                            onClicked: AppController.copySecret(card.ftp.password || "")
                        }
                        Button {
                            objectName: "ftpCopyFingerprintButton"
                            variant: "text"
                            size: "sm"
                            visible: card.requireTls && card.certFingerprintFormatted.length > 0
                            text: qsTr("Copy fingerprint")
                            onClicked: AppController.copyText(card.certFingerprintFormatted)
                        }
                        Button {
                            objectName: "ftpRotateButton"
                            variant: "text"
                            size: "sm"
                            text: qsTr("New password")
                            onClicked: FtpShare.rotateCredentials()
                        }
                        Button {
                            objectName: "ftpOtherAddressButton"
                            variant: "text"
                            size: "sm"
                            visible: card.urls.length > 1
                            text: qsTr("Try another address")
                            onClicked: FtpShare.useAddress(((card.ftp.address || 0) + 1) % card.urls.length)
                        }
                    }
                }
            }

            Txt {
                objectName: "ftpTlsReuseHint"
                width: parent.width
                visible: card.requireTls && card.ftp.tlsReuseRejected === true
                role: "bodySmall"
                color: Theme.error
                wrapMode: Text.Wrap
                text: qsTr("Your file manager didn't reuse the secure session for file transfers. Try another file manager such as MiXplorer or Solid Explorer, or turn off Require encryption (FTPS) above on a trusted network.")
            }

            Item {
                objectName: "ftpKeptOut"
                width: parent.width
                height: Math.max(ftpKeptOutText.height, ftpDoctorBtn.height)
                visible: card.ftp.keptOut === true

                Txt {
                    id: ftpKeptOutText
                    anchors.left: parent.left
                    anchors.right: ftpDoctorBtn.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    color: Theme.error
                    wrapMode: Text.Wrap
                    text: qsTr("Your phone may not be able to reach FTP: Windows treats this network as public, or its firewall doesn't let NectarLink in.")
                }
                Button {
                    id: ftpDoctorBtn
                    objectName: "ftpDoctorButton"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Connection Doctor")
                    onClicked: AppController.runDoctor()
                }
            }
        }
    }
}
