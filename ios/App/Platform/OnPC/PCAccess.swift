// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Contacts
import Foundation
import Observation
import Photos

/// What of this iPhone the paired PCs may look at while NectarLink is open. Off until the
/// user turns it on, and iOS asks only then.
@MainActor
@Observable
final class PCAccess {
    enum Thing: String, CaseIterable, Hashable, Sendable {
        case photos, contacts

        fileprivate var key: String { "onPC.\(rawValue)" }
    }

    enum Permission: Equatable, Sendable {
        case undecided
        case allowed
        /// Only what the user picked.
        case limited
        case refused
    }

    private(set) var on: Set<Thing>
    private(set) var permissions: [Thing: Permission] = [:]
    /// A PC is looking at the photos right now.
    private(set) var photosInUse = false
    /// Called when what may be seen changed.
    @ObservationIgnored var changed: (@MainActor () -> Void)?

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var useEnds: Task<Void, Never>?
    /// How long after its last request a PC counts as looking.
    private static let useLasts = Duration.seconds(45)

    init(defaults: UserDefaults) {
        self.defaults = defaults
        on = Set(Thing.allCases.filter { defaults.bool(forKey: $0.key) })
        permissions = Self.readPermissions()
    }

    func isOn(_ thing: Thing) -> Bool { on.contains(thing) }
    func permission(_ thing: Thing) -> Permission { permissions[thing] ?? .undecided }

    /// Whether PCs can use it: turned on here and allowed by iOS.
    func isShared(_ thing: Thing) -> Bool { isOn(thing) && [.allowed, .limited].contains(permission(thing)) }

    /// Turns it on, asking iOS the first time. False when iOS doesn't allow it.
    @discardableResult
    func turnOn(_ thing: Thing) async -> Bool {
        if permission(thing) == .undecided {
            switch thing {
            case .photos: _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
            case .contacts: _ = try? await CNContactStore().requestAccess(for: .contacts)
            }
        }
        set(thing, true)
        refresh()
        return isShared(thing)
    }

    func turnOff(_ thing: Thing) {
        set(thing, false)
        if thing == .photos { photosInUse = false }
        changed?()
    }

    /// It may have been changed in Settings.
    func refresh() {
        #if DEBUG
        guard !isMadeUp else { return }
        #endif
        permissions = Self.readPermissions()
        changed?()
    }

    #if DEBUG
    /// For previews and UI tests, where nobody answers iOS's question.
    func pretend(_ thing: Thing, _ permission: Permission) {
        isMadeUp = true
        on.insert(thing)
        permissions[thing] = permission
    }
    @ObservationIgnored private var isMadeUp = false
    #endif

    /// A PC asked for photos just now.
    func photosWereAskedFor() {
        if !photosInUse { photosInUse = true }
        useEnds?.cancel()
        useEnds = Task {
            guard (try? await Task.sleep(for: Self.useLasts)) != nil else { return }
            photosInUse = false
        }
    }

    private func set(_ thing: Thing, _ isOn: Bool) {
        if isOn { on.insert(thing) } else { on.remove(thing) }
        defaults.set(isOn, forKey: thing.key)
    }

    /// The same question, for the core's threads.
    nonisolated static func isShared(_ thing: Thing, in defaults: UserDefaults) -> Bool {
        defaults.bool(forKey: thing.key) && [.allowed, .limited].contains(readPermissions()[thing] ?? .undecided)
    }

    nonisolated static var arePhotosLimited: Bool { PHPhotoLibrary.authorizationStatus(for: .readWrite) == .limited }

    nonisolated private static func readPermissions() -> [Thing: Permission] {
        let photos: Permission = switch PHPhotoLibrary.authorizationStatus(for: .readWrite) {
        case .notDetermined: .undecided
        case .authorized: .allowed
        case .limited: .limited
        default: .refused
        }
        let contacts: Permission = switch CNContactStore.authorizationStatus(for: .contacts) {
        case .notDetermined: .undecided
        case .authorized: .allowed
        case .limited: .limited
        default: .refused
        }
        return [.photos: photos, .contacts: contacts]
    }
}
