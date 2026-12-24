import Foundation

typealias OSStatus = Int32
let errSecItemNotFound: OSStatus = -25300

/// The keychain isn't there on Linux: the tests bring their own.
struct KeychainStore: SecretStore {
    init(service: String) {}
    func read(_ name: String) throws(SecretStoreError) -> Data? { throw .failed(-1) }
    func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool { throw .failed(-1) }
    func remove(_ name: String) throws(SecretStoreError) { throw .failed(-1) }
}
