// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import AppIntents
import Foundation

// In the app and in the widget extension: the app starts and changes it, the extension draws it.

/// The microphone or the recorder on the lock screen, as long as it's on.
struct SoundActivity: ActivityAttributes, Sendable {
    enum Kind: String, Codable, Sendable { case microphone, recorder }

    struct ContentState: Codable, Hashable, Sendable {
        /// When it would have begun without its pauses. Nothing while it stands still.
        var since: Date?
        /// How long it has been, for while it stands still.
        var seconds: Double
        var isInterrupted = false
    }

    var kind: Kind
    var pcName: String
}

/// Set by the app. The extension has the same intents and never this: iOS runs them in the app.
@MainActor
enum SoundDesk {
    static var stop: (@MainActor (SoundActivity.Kind) async -> Void)?
    /// Pauses, or goes on.
    static var pause: (@MainActor () -> Void)?
}

struct StopSound: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.stop_sound", defaultValue: "Stop")
    static let isDiscoverable = false
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.stop_sound", defaultValue: "Stop"))
    var isRecorder: Bool

    init() {}
    init(_ kind: SoundActivity.Kind) { isRecorder = kind == .recorder }

    func perform() async throws -> some IntentResult {
        await SoundDesk.stop?(isRecorder ? .recorder : .microphone)
        return .result()
    }
}

struct PauseRecording: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.pause_recording", defaultValue: "Pause or go on")
    static let isDiscoverable = false
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    init() {}

    func perform() async throws -> some IntentResult {
        await SoundDesk.pause?()
        return .result()
    }
}
