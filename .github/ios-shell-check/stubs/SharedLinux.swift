@_exported import Security
import Foundation

public struct KeychainStore: SecretStore {
    public init(service: String) {}
    public func read(_ name: String) throws(SecretStoreError) -> Data? { nil }
    public func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool { true }
    public func remove(_ name: String) throws(SecretStoreError) {}
}
