// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

Item {
    id: root
    width: 720
    height: 1100

    FtpShareCard {
        id: card
        width: 640
    }

    function makeState(over) {
        return JSON.stringify(Object.assign({
            running: false,
            starting: false,
            problem: "",
            endedReason: "",
            requireTls: true,
            onlyPairedIps: true,
            folders: [],
            urls: [],
            url: "",
            host: "",
            port: 2121,
            passiveStart: 53330,
            passiveEnd: 53345,
            username: "",
            password: "",
            certFingerprint: "",
            certFingerprintFormatted: "",
            address: 0,
            qrPath: "",
            qrSize: 0,
            keptOut: false,
            activeConnections: 0,
            tlsReuseRejected: false
        }, over || {}))
    }

    TestCase {
        name: "FtpShareCard"
        when: windowShown

        function init() {
            FtpShare.state = root.makeState({})
            FtpShare.calls = []
            AppController.copied = ""
            AppController.copiedSecret = ""
        }

        function test_off_by_default_and_shows_no_folders_hint() {
            const toggle = findChild(card, "ftpShareToggle")
            const hint = findChild(card, "ftpNoFoldersHint")
            const live = findChild(card, "ftpLiveDetails")
            const plainWarn = findChild(card, "ftpPlainWarning")
            compare(toggle.checked, false)
            compare(hint.visible, true)
            compare(live.visible, false)
            compare(plainWarn.visible, false)
        }

        function test_plain_ftp_warning_shows_when_tls_disabled() {
            FtpShare.state = root.makeState({ requireTls: false })
            const plainWarn = findChild(card, "ftpPlainWarning")
            compare(plainWarn.visible, true)
        }

        function test_live_details_and_firewall_warning_and_actions() {
            const fp = "AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99"
            FtpShare.state = root.makeState({
                running: true,
                folders: [{ index: 0, name: "Photos", path: "C:/Photos", writable: false }],
                urls: ["ftpes://nl_abc123:secretpass@192.168.1.5:2121", "ftpes://nl_abc123:secretpass@10.0.0.5:2121"],
                url: "ftpes://nl_abc123:secretpass@192.168.1.5:2121",
                host: "192.168.1.5",
                port: 2121,
                username: "nl_abc123",
                password: "secretpass",
                certFingerprint: "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899",
                certFingerprintFormatted: fp,
                keptOut: true
            })
            waitForRendering(card)
            const live = findChild(card, "ftpLiveDetails")
            const keptOut = findChild(card, "ftpKeptOut")
            const fpLine = findChild(card, "ftpFingerprintLine")
            const copyUrlBtn = findChild(card, "ftpCopyUrlButton")
            const copyPassBtn = findChild(card, "ftpCopyPasswordButton")
            const copyFpBtn = findChild(card, "ftpCopyFingerprintButton")
            const rotateBtn = findChild(card, "ftpRotateButton")
            const otherBtn = findChild(card, "ftpOtherAddressButton")
            compare(live.visible, true)
            compare(keptOut.visible, true)
            compare(fpLine.visible, true)
            compare(copyFpBtn.visible, true)
            compare(otherBtn.visible, true)

            mouseClick(copyUrlBtn)
            compare(AppController.copiedSecret, "ftpes://nl_abc123:secretpass@192.168.1.5:2121")
            compare(AppController.copied, "")
            mouseClick(copyPassBtn)
            compare(AppController.copiedSecret, "secretpass")
            mouseClick(copyFpBtn)
            compare(AppController.copied, fp)

            mouseClick(rotateBtn)
            mouseClick(otherBtn)
            compare(FtpShare.calls, ["rotate", "address:1"])
        }

        function test_tls_reuse_hint_shows_only_when_rejected_and_tls_required() {
            const hint = findChild(card, "ftpTlsReuseHint")
            compare(hint.visible, false)

            FtpShare.state = root.makeState({
                running: true,
                requireTls: true,
                tlsReuseRejected: true
            })
            waitForRendering(card)
            compare(hint.visible, true)

            FtpShare.state = root.makeState({
                running: true,
                requireTls: false,
                tlsReuseRejected: true
            })
            waitForRendering(card)
            compare(hint.visible, false)
        }
    }
}
