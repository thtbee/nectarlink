// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Testing
@testable import NectarLink

@Suite("iPhone over Bluetooth")
struct BluetoothTests {
    @Test("the next step is what notifications need", arguments: [
        ("off", "off", "off", PhoneBridge.Step.setUp), ("setup", "setup", "setup", .wait), ("blocked", "on", "on", .allow),
        ("on", "blocked", "setup", .nothing), ("off", "on", "on", .wait), ("later-word", "", "off", .setUp),
    ])
    func steps(notifications: String, media: String, battery: String, step: PhoneBridge.Step) {
        #expect(PhoneBridge(notifications: notifications, media: media, battery: battery).step == step)
    }
}
