import Foundation
public class UNMutableNotificationContent { public init() {}; public var title = "", body = "", threadIdentifier = ""; public var userInfo: [AnyHashable: Any] = [:] }
public class UNNotificationRequest { public init(identifier: String, content: UNMutableNotificationContent, trigger: Int?) {} }
public final class UNUserNotificationCenter: @unchecked Sendable {
    public static func current() -> UNUserNotificationCenter { UNUserNotificationCenter() }
    public func add(_ request: UNNotificationRequest) {}
    public func removeDeliveredNotifications(withIdentifiers: [String]) {}
    public func removePendingNotificationRequests(withIdentifiers: [String]) {}
}
