// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Darwin
import Foundation
import NectarlinkCore
import Synchronization
import Testing

/// The real core, in the simulator: it starts, keeps who it is, pairs with a PC and
/// exchanges text with it. The PC is the command-line client running on the same Mac;
/// `ios/scripts/test.sh` starts it and says so in the environment.
@Suite("Core", .serialized)
struct CoreTests {
    /// The link of a PC that waits to be paired, and the text it sends once it is.
    private static let pcLink = ProcessInfo.processInfo.environment["NL_PC_LINK"]
    private static let pcText = ProcessInfo.processInfo.environment["NL_PC_TEXT"]
    private static let phoneText = ProcessInfo.processInfo.environment["NL_PHONE_TEXT"]

    @Test func startsAndKeepsItsIdentity() async throws {
        let phone = try TestPhone()
        defer { phone.remove() }

        let clock = ContinuousClock()
        var node: NectarlinkNode?
        let first = try clock.measure { node = try phone.start() }
        let id = try #require(node).deviceId()
        await node?.shutdown()
        node = nil

        let again = try clock.measure { node = try phone.start() }
        #expect(try #require(node).deviceId() == id)
        measured("start_first", first)
        measured("start_again", again)
        measured("memory_mb", Double(memoryFootprint()) / 1_048_576)
        await node?.shutdown()

        // "NLK1", then who sealed it: 3 is the iPhone's keychain.
        let file = try Data(contentsOf: phone.data.appending(path: "identity.key"))
        #expect(file.prefix(4) == Data("NLK1".utf8))
        #expect(file[4] == 3)
        // Generous: a hosted Mac is slower than an iPhone.
        #expect(first < .seconds(5))
    }

    @Test func aKeyThatIsGoneIsSaidAndCanBeSetAside() async throws {
        let phone = try TestPhone()
        defer { phone.remove() }
        let node = try phone.start()
        let old = node.deviceId()
        await node.shutdown()

        // As after moving to another iPhone: the files are here, the key isn't.
        phone.key = SymmetricKey(size: .bits256)
        #expect(throws: NectarlinkError.self) { try phone.start() }
        try setDeviceKeyAside(dataDir: phone.data.path(percentEncoded: false))
        let new = try phone.start()
        #expect(new.deviceId() != old)
        await new.shutdown()
    }

    @Test(.enabled(if: pcLink != nil, "needs ios/scripts/test.sh"), .timeLimit(.minutes(2)))
    func pairsAndExchangesTextWithAPC() async throws {
        let link = try #require(Self.pcLink)
        let pcText = try #require(Self.pcText)
        let phoneText = try #require(Self.phoneText)
        let phone = try TestPhone()
        defer { phone.remove() }
        let clock = ContinuousClock()

        let node = try phone.start()
        let pairing = clock.now
        try await node.pairingJoin(link: link)
        measured("pair", clock.now - pairing)

        let pc = try #require(try node.pairedDevices().first)
        #expect(pc.info.name == "Test PC")
        try await until("connected") { try node.isOnline(pc.id) }
        try await until("the app hears of its new PC") { phone.listener.paired == [pc.id] }

        // The script looks for this in the file where the PC puts text it gets.
        try await node.sendClipboard(id: pc.id, text: phoneText)
        try await until("the PC's text is here", within: .seconds(60)) { phone.platform.texts.contains(pcText) }

        // Closed and opened again, the app finds its PC by itself.
        await node.shutdown()
        let reopened = try phone.start()
        let back = clock.now
        try await until("connected again") { try reopened.isOnline(pc.id) }
        measured("reconnect", clock.now - back)
        await reopened.shutdown()
    }
}

/// An iPhone with folders of its own.
private final class TestPhone {
    let folder: URL
    let platform = TestPlatform()
    let listener = TestListener()
    var key = SymmetricKey(size: .bits256)

    var data: URL { folder.appending(path: "data", directoryHint: .isDirectory) }

    init() throws {
        folder = URL.temporaryDirectory.appending(path: "nl-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    func start() throws -> NectarlinkNode {
        try NectarlinkNode.start(
            options: NodeOptions(
                dataDir: data.path(percentEncoded: false),
                device: DeviceInfo(name: "Test iPhone", kind: .phone, os: "ios", osVersion: "26.0", model: nil, accent: nil),
                appVersion: "0.1.7",
                power: .notApplicable,
                awayMode: false,
                downloadsDir: folder.appending(path: "received").path(percentEncoded: false),
                copiedOnFrom: "",
                usbPort: nil,
                lanDiscovery: false
            ),
            platform: platform,
            keyProtector: TestKey(key: key),
            listener: listener
        )
    }

    func remove() {
        try? FileManager.default.removeItem(at: folder)
    }
}

private final class TestPlatform: Platform {
    private let received = Mutex<[String]>([])

    var texts: [String] { received.withLock { $0 } }

    func setClipboard(text: String) -> Bool {
        received.withLock { $0.append(text) }
        return true
    }

    func setClipboardRich(text: String, html: String?, rtf: String?) -> Bool {
        setClipboard(text: text)
    }
}

private final class TestListener: EventListener {
    private let added = Mutex<[String]>([])

    var paired: [String] { added.withLock { $0 } }

    func onEvent(event: Event) {
        if case .deviceAdded(let device) = event {
            added.withLock { $0.append(device.id) }
        }
    }
}

private final class TestKey: KeyProtector {
    private let key: SymmetricKey

    init(key: SymmetricKey) {
        self.key = key
    }

    func protect(plaintext: Data) throws -> Data {
        guard let sealed = try AES.GCM.seal(plaintext, using: key).combined else {
            throw NectarlinkError.Internal(reason: "nothing sealed")
        }
        return sealed
    }

    func unprotect(ciphertext: Data) throws -> Data {
        do {
            return try AES.GCM.open(AES.GCM.SealedBox(combined: ciphertext), using: key)
        } catch {
            throw NectarlinkError.Internal(reason: "can't open it")
        }
    }
}

private struct TimedOut: Error, CustomStringConvertible {
    let what: String
    var description: String { "timed out: \(what)" }
}

private func until(_ what: String, within limit: Duration = .seconds(20), _ done: () throws -> Bool) async throws {
    let end = ContinuousClock.now + limit
    while try !done() {
        guard ContinuousClock.now < end else { throw TimedOut(what: what) }
        try await Task.sleep(for: .milliseconds(20))
    }
}

extension NectarlinkNode {
    fileprivate func isOnline(_ id: String) throws -> Bool {
        guard case .online = try pairedDevices().first(where: { $0.id == id })?.link else { return false }
        return true
    }
}

/// A line test.sh picks out of the log for the run's summary.
private func measured(_ name: String, _ value: some Any) {
    print("NL-MEASURED \(name) \(value)")
}

/// What iOS counts against the app, in bytes.
private func memoryFootprint() -> UInt64 {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
    let result = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
            task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
        }
    }
    return result == KERN_SUCCESS ? info.phys_footprint : 0
}
