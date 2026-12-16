// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

Item {
    id: root
    width: 720
    height: 900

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
            onlyPairedIps: false,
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
            address: 0,
            qrPath: "",
            qrSize: 0,
            keptOut: false,
            activeConnections: 0
        }, over || {}))
    }

    TestCase {
        name: "FtpShareCard"
        when: windowShown

        function init() {
            FtpShare.state = root.makeState({})
            FtpShare.calls = []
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
            FtpShare.state = root.makeState({
                running: true,
                folders: [{ index: 0, name: "Photos", path: "C:/Photos", writable: false }],
                urls: ["ftpes://nl_abc123:secretpass@192.168.1.5:2121", "ftpes://nl_abc123:secretpass@10.0.0.5:2121"],
                url: "ftpes://nl_abc123:secretpass@192.168.1.5:2121",
                host: "192.168.1.5",
                port: 2121,
                username: "nl_abc123",
                password: "secretpass",
                keptOut: true
            })
            const live = findChild(card, "ftpLiveDetails")
            const keptOut = findChild(card, "ftpKeptOut")
            const rotateBtn = findChild(card, "ftpRotateButton")
            const otherBtn = findChild(card, "ftpOtherAddressButton")
            compare(live.visible, true)
            compare(keptOut.visible, true)
            compare(otherBtn.visible, true)

            mouseClick(rotateBtn)
            mouseClick(otherBtn)
            compare(FtpShare.calls, ["rotate", "address:1"])
        }
    }
}
