// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Every link the app itself opens, in one place and nowhere else: never in
// a translation, a setting or anything that arrives over the network, so
// nothing can repoint one. Open them by key with open(); a test pins each
// address (src/app_links.rs).
QtObject {
    id: links

    readonly property string discord: "https://nectarlink.org/discord"
    readonly property string x: "https://x.com/thtbee_"
    readonly property string donate: "https://buymeacoffee.com/thtbee_"
    readonly property string repo: "https://github.com/offhive/nectarlink"
    readonly property string releases: "https://github.com/offhive/nectarlink/releases"
    readonly property string latestRelease: "https://github.com/offhive/nectarlink/releases/latest"
    readonly property string privacy: "https://github.com/offhive/nectarlink/blob/main/docs/guide/privacy-and-security.md"
    readonly property string pcAsMonitor: "https://github.com/offhive/nectarlink/blob/main/docs/guide/pc-to-pc.md#as-a-monitor"
    readonly property string androidSdkTerms: "https://developer.android.com/studio/terms"
    readonly property string oemUsb: "https://developer.android.com/studio/run/oem-usb"
    readonly property string vbCable: "https://vb-audio.com/Cable/"

    // The hosts these may point at; anything else isn't opened.
    readonly property var hosts: ["nectarlink.org", "x.com", "buymeacoffee.com", "github.com", "developer.android.com", "vb-audio.com"]

    // The address for `key`, or "" for a key that isn't one of the above.
    function url(key) {
        switch (key) {
        case "discord": return discord
        case "x": return x
        case "donate": return donate
        case "repo": return repo
        case "releases": return releases
        case "latestRelease": return latestRelease
        case "privacy": return privacy
        case "pcAsMonitor": return pcAsMonitor
        case "androidSdkTerms": return androidSdkTerms
        case "oemUsb": return oemUsb
        case "vbCable": return vbCable
        default: return ""
        }
    }

    // Whether `address` is https on one of the hosts above.
    function allowed(address) {
        const match = /^https:\/\/([^\/:?#]+)(?:[\/?#]|$)/.exec(address)
        return match !== null && hosts.indexOf(match[1]) >= 0
    }

    // Opens issue `number` in the repository (a report's, from Your reports).
    function openIssue(number) {
        const n = Number(number)
        if (!Number.isInteger(n) || n <= 0)
            return false
        return Qt.openUrlExternally(repo + "/issues/" + n)
    }

    // Opens the link `key`; an unknown key opens nothing.
    function open(key) {
        const address = url(key)
        if (address.length === 0 || !allowed(address)) {
            console.warn("Links: not opening", key)
            return false
        }
        return Qt.openUrlExternally(address)
    }
}
