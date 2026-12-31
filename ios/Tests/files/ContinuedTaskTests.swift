// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import BackgroundTasks
import Foundation
import Testing
@testable import NectarLink

/// What iOS says when the app asks for time in the background, with the Info.plist the app
/// really has: the identifier, and background modes that are there for other things.
@MainActor
@Suite("Continued task", .serialized)
struct ContinuedTaskTests {
    @Test func theIdentifierIsPermitted() {
        let permitted = Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String]
        #expect(permitted?.contains(SystemContinuedRun.prefix + "*") == true)
    }

    /// The simulator has no background tasks, so "unavailable" is a right answer there. "Not
    /// permitted" is not: it would mean that a mode is missing.
    @Test(.timeLimit(.minutes(1))) func iOSNeverSaysNotPermitted() async throws {
        let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String] ?? []
        let answer = try await ask()
        print("NL-MEASURED continued_task_answer \(answer) (background modes: \(modes))")
        #expect(answer != BGTaskScheduler.Error.Code.notPermitted.rawValue)
    }

    /// Asks once, with a name of its own. It has to be registered first: iOS ends an app that
    /// asks for a task it never registered.
    private func ask() async throws -> Int {
        let identifier = SystemContinuedRun.prefix + UUID().uuidString
        let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { $0.setTaskCompleted(success: true) }
        try #require(registered)
        defer { BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier) }
        return await Self.submit(identifier)
    }

    /// 0 when it was taken, or the error's code.
    private nonisolated static func submit(_ identifier: String) async -> Int {
        let request = BGContinuedProcessingTaskRequest(identifier: identifier, title: "Test", subtitle: "Test")
        do {
            if #available(iOS 27, *) {
                try await BGTaskScheduler.shared.submitTaskRequest(request)
            } else {
                try BGTaskScheduler.shared.submit(request)
            }
            return 0
        } catch {
            return (error as NSError).code
        }
    }

    /// Whatever iOS answers, the app hears of it: a refusal must never look like a promise.
    @Test(.timeLimit(.minutes(1))) func aRefusalReachesTheApp() async throws {
        let answer = try await ask()
        let run = SystemContinuedRun()
        var ends: [ContinuedRunEnd] = []
        #expect(run.start(title: "Test", subtitle: "Test") { ends.append($0) })
        try await Task.sleep(for: .seconds(2))
        if answer == BGTaskScheduler.Error.Code.unavailable.rawValue { #expect(ends == [.refused]) }
        run.finish(success: true)
        #expect(ends.count <= 1)
    }
}
