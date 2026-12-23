import BackgroundTasks
import SwiftUI
import UIKit

func say(_ text: String) {
    print("PROBE \(text)")
    fflush(stdout)
}

func describe(_ error: Error) -> String {
    let e = error as NSError
    let names = [1: "unavailable", 2: "tooManyPendingTaskRequests", 3: "notPermitted", 4: "immediateRunIneligible"]
    return "\(e.domain) code \(e.code) (\(names[e.code] ?? "?")) \(e.userInfo)"
}

@MainActor final class Delegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String] ?? []
        let ids = Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String] ?? []
        say("system \(UIDevice.current.systemVersion) modes \(modes) permitted \(ids)")
        say("backgroundRefreshStatus \(application.backgroundRefreshStatus.rawValue)")
        return true
    }
}

@main struct ProbeApp: App {
    @UIApplicationDelegateAdaptor(Delegate.self) var delegate
    @Environment(\.scenePhase) var phase
    @State var ran = false

    var body: some Scene {
        WindowGroup {
            Text("probe").onChange(of: phase, initial: true) { _, now in
                guard now == .active, !ran else { return }
                ran = true
                run()
            }
        }
    }

    func run() {
        let base = Bundle.main.bundleIdentifier!
        for id in ["\(base).listed.*", "\(base).listed.exact", "\(base).unlisted"] {
            let ok = BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: nil) { task in
                say("HANDLER ran for registration \(id), task \(task.identifier), \(type(of: task))")
                if let task = task as? BGContinuedProcessingTask {
                    task.progress.totalUnitCount = 5
                    task.expirationHandler = { say("EXPIRED \(task.identifier)") }
                    for i in 1...5 {
                        Thread.sleep(forTimeInterval: 1)
                        task.progress.completedUnitCount = Int64(i)
                    }
                    say("FINISHED \(task.identifier)")
                }
                task.setTaskCompleted(success: true)
            }
            say("register \(id): \(ok)")
        }
        for id in ["\(base).listed.\(UUID().uuidString)", "\(base).listed.exact", "\(base).unlisted"] {
            for strategy in [BGContinuedProcessingTaskRequest.SubmissionStrategy.fail, .queue] {
                let request = BGContinuedProcessingTaskRequest(identifier: id, title: "Probe", subtitle: "Counting")
                request.strategy = strategy
                do {
                    try BGTaskScheduler.shared.submit(request)
                    say("submit \(id) \(strategy == .fail ? "fail" : "queue"): OK")
                } catch {
                    say("submit \(id) \(strategy == .fail ? "fail" : "queue"): \(describe(error))")
                }
            }
        }
        // The other kind of task, known to need the mode: shows whether the
        // simulator looks at the mode at all.
        do {
            try BGTaskScheduler.shared.submit(BGProcessingTaskRequest(identifier: "\(base).listed.exact"))
            say("submit BGProcessingTaskRequest: OK")
        } catch {
            say("submit BGProcessingTaskRequest: \(describe(error))")
        }
        BGTaskScheduler.shared.getPendingTaskRequests { requests in
            say("pending \(requests.map(\.identifier))")
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) {
            say("DONE")
            exit(0)
        }
    }
}
