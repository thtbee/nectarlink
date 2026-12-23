// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI

@main
struct NectarLinkApp: App {
    @State private var model: AppModel
    @State private var router = Router()

    init() {
        #if DEBUG
        if let state = PreviewModel.requested() {
            _model = State(initialValue: PreviewModel.make(state))
            return
        }
        #endif
        _model = State(initialValue: AppModel())
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .environment(router)
        }
    }
}
