@_exported import Security
@_exported import UniformTypeIdentifiers
import Foundation
import Synchronization
public enum FileProtectionType: Sendable { case complete, completeUnlessOpen, completeUntilFirstUserAuthentication }
/// The same knock, inside one process.
public struct DarwinSignal: Hashable, Sendable {
    public static let outbox = DarwinSignal(name: "app.nectarlink.outbox"), outboxState = DarwinSignal(name: "app.nectarlink.outbox.state")
    static let listeners = Mutex<[String: [UUID: AsyncStream<Void>.Continuation]]>([:])
    public let name: String
    public init(name: String) { self.name = name }
    public func post() { Self.listeners.withLock { $0[name] ?? [:] }.values.forEach { $0.yield() } }
    public func stream() -> AsyncStream<Void> {
        let (stream, continuation) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1)), id = UUID(), name = name
        Self.listeners.withLock { $0[name, default: [:]][id] = continuation }
        continuation.onTermination = { _ in _ = Self.listeners.withLock { $0[name]?.removeValue(forKey: id) } }
        return stream
    }
}
/// None of these tests keeps a secret.
public struct KeychainStore: SecretStore {
    public init(service: String) {}
    public func read(_ name: String) throws(SecretStoreError) -> Data? { nil }
    public func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool { true }
    public func remove(_ name: String) throws(SecretStoreError) {}
}
