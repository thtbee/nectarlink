import Foundation
import NectarlinkCore
import Observation

extension String {
    init(localized key: StaticString, defaultValue: String, comment: StaticString? = nil) { self = defaultValue }
}
enum ThisDevice {
    @MainActor static var defaultName: String { "iPhone" }
    @MainActor static func info(name: String, installID: String?) -> DeviceInfo {
        DeviceInfo(name: name, kind: .phone, os: "ios", osVersion: "26", model: nil, accent: nil, installId: installID)
    }
}
@MainActor @Observable final class Notifier {}
@MainActor @Observable final class UnlockDesk {
    func expect(_ pc: String) {}
    func expectNothing(_ pc: String) {}
    func ask(_ question: UnlockQuestion) async -> Bool { true }
}
struct UnlockQuestion { enum Kind { case unlock }; init(_ kind: Kind, pc: String, pcName: String, accountName: String) {} }
@MainActor @Observable final class PCAccess {
    enum Thing: String, CaseIterable, Hashable, Sendable { case photos, contacts }
    init(defaults: UserDefaults) {}
}
@MainActor final class BackgroundTime {
    var remaining: Duration { .seconds(30) }
    func begin() {}
    func end() {}
}
