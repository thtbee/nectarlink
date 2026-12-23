// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation

/// The words the components bring themselves, looked up in the app's own texts.
enum NLWords {
    static var loading: String { String(localized: "common.loading", defaultValue: "Loading") }
    static var close: String { String(localized: "common.close", defaultValue: "Close") }
    static var cancel: String { String(localized: "common.cancel", defaultValue: "Cancel") }
    static var connected: String { String(localized: "state.connected", defaultValue: "Connected") }
    static var connecting: String { String(localized: "state.connecting", defaultValue: "Connecting…") }
    static var offline: String { String(localized: "state.offline", defaultValue: "Offline") }
    static var on: String { String(localized: "state.on", defaultValue: "On") }
    static var off: String { String(localized: "state.off", defaultValue: "Off") }
    static var locked: String { String(localized: "state.locked", defaultValue: "Turned off on the PC") }
    static var failed: String { String(localized: "state.failed", defaultValue: "Didn't work") }
    static var charging: String { String(localized: "state.charging", defaultValue: "Charging") }
}
