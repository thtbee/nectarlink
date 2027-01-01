// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The app's own links: fixed addresses, https on known hosts, by key only.
TestCase {
    name: "Links"

    function test_the_addresses_are_pinned() {
        compare(Links.url("discord"), "https://nectarlink.org/discord")
        compare(Links.url("x"), "https://x.com/thtbee_")
        compare(Links.url("donate"), "https://buymeacoffee.com/thtbee_")
        compare(Links.url("repo"), "https://github.com/offhive/nectarlink")
        compare(Links.url("vbCable"), "https://vb-audio.com/Cable/")
    }

    function test_an_unknown_key_opens_nothing() {
        compare(Links.url("https://evil.example"), "")
        ignoreWarning(/Links: not opening/)
        verify(!Links.open("somewhere"))
    }

    function test_only_https_on_known_hosts() {
        verify(Links.allowed("https://nectarlink.org/discord"))
        verify(!Links.allowed("http://nectarlink.org/discord"))
        verify(!Links.allowed("https://discord.gg.evil.example/x"))
        verify(!Links.allowed("https://evil.example/?discord.gg"))
        verify(!Links.allowed("javascript:alert(1)"))
        verify(!Links.allowed("https://vb-audio.com.example/Cable/"))
        for (const key of ["discord", "x", "donate", "repo", "releases", "latestRelease", "privacy", "pcAsMonitor", "androidSdkTerms", "oemUsb", "vbCable"])
            verify(Links.allowed(Links.url(key)), key)
    }
}
