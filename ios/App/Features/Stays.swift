// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// How long something shows that goes away by itself. In a UI test it stays: on a busy Mac ten
/// seconds can lie between finding a button and pressing it, and then it would be gone.
enum Stays {
    static func seconds(_ usual: Double) -> Double {
        #if DEBUG
        if ScreenStates.isActive { return 120 }
        #endif
        return usual
    }
}
