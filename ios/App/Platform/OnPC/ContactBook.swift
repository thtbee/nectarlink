// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Contacts
import CryptoKit
import Foundation
import NectarlinkCore
import Synchronization
import UIKit

/// This iPhone's contacts for a PC (docs/protocol/contacts.md), and whole as vCards for a
/// backup there. Its calls block: they come on the core's threads. Nothing is ever logged.
final class ContactBook: Sendable {
    static let photoLimit = 16 * 1024
    static let photoSide = 96
    static let numbersKept = 16
    static let pageBytes = 256 * 1024
    static let cardLimit = 256 * 1024

    /// What's needed to search and sort: the photo is read only for those that are shown.
    struct Entry: Equatable, Sendable {
        var id: String
        var name: String
        var numbers: [ContactNumber]
    }

    /// Read once, until something changes.
    private let entries = Mutex<[Entry]?>(nil)

    func forget() {
        entries.withLock { $0 = nil }
    }

    // MARK: Browsing

    /// Fails when they can't be read, so a PC doesn't take that for a phone without contacts.
    func list(query: String?, offset: Int, limit: Int) throws -> [Contact] {
        let all: [Entry]
        do {
            all = try entries.withLock { kept in
                if let kept { return kept }
                let read = try Self.read()
                kept = read
                return read
            }
        } catch {
            throw ReadFailure.Failed(reason: "the contacts can't be read")
        }
        let store = CNContactStore()
        return Self.page(all, query: query, offset: offset, limit: limit).map { entry in
            Contact(id: entry.id, name: entry.name, numbers: entry.numbers, starred: false, photo: Self.photo(entry.id, in: store))
        }
    }

    static func page(_ all: [Entry], query: String?, offset: Int, limit: Int) -> [Entry] {
        let query = query?.trimmingCharacters(in: .whitespaces) ?? ""
        let matching = query.isEmpty ? all : all.filter { matches($0, query) }
        return Array(matching.dropFirst(max(0, offset)).prefix(max(0, limit)))
    }

    /// By name without regard to case or accents, or by number without regard to how it's written.
    static func matches(_ entry: Entry, _ query: String) -> Bool {
        if entry.name.localizedStandardContains(query) { return true }
        let digits = query.filter(\.isNumber)
        guard !digits.isEmpty, query.allSatisfy({ $0.isNumber || " +-()./".contains($0) }) else { return false }
        return entry.numbers.contains { $0.number.filter(\.isNumber).contains(digits) }
    }

    private static func read() throws -> [Entry] {
        let request = CNContactFetchRequest(keysToFetch: [
            CNContactFormatter.descriptorForRequiredKeys(for: .fullName),
            CNContactOrganizationNameKey as CNKeyDescriptor,
            CNContactPhoneNumbersKey as CNKeyDescriptor,
        ])
        request.sortOrder = .userDefault
        var entries: [Entry] = []
        try CNContactStore().enumerateContacts(with: request) { contact, _ in
            guard !contact.phoneNumbers.isEmpty else { return }
            let numbers = contact.phoneNumbers.prefix(numbersKept).map { number in
                ContactNumber(
                    number: number.value.stringValue,
                    label: number.label.map { CNLabeledValue<CNPhoneNumber>.localizedString(forLabel: $0) }
                )
            }
            let name = CNContactFormatter.string(from: contact, style: .fullName) ?? contact.organizationName
            entries.append(Entry(id: contact.identifier, name: name.isEmpty ? numbers[0].number : name, numbers: Array(numbers)))
        }
        return entries.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private static func photo(_ id: String, in store: CNContactStore) -> Data? {
        let contact = try? store.unifiedContact(withIdentifier: id, keysToFetch: [CNContactThumbnailImageDataKey as CNKeyDescriptor])
        guard let data = contact?.thumbnailImageData, let image = UIImage(data: data) else { return nil }
        return PhotoLibrary.jpeg(image, side: photoSide, limit: photoLimit)
    }

    // MARK: Backup

    /// Up to `limit` contacts after number `after`. iOS gives contacts no numbers, so it's their
    /// place in the order of their IDs, which holds while nothing changes: `mark` says whether it did.
    func backup(after: Int64, limit: Int, seen: String?) -> BackupContactsPage? {
        let store = CNContactStore()
        let mark = after <= 0 ? Self.mark(store) : nil
        if let mark, mark == seen {
            return BackupContactsPage(readable: true, same: true, cards: [], next: nil, mark: mark, leftOut: 0)
        }
        var ids: [String] = []
        do {
            let request = CNContactFetchRequest(keysToFetch: [CNContactIdentifierKey as CNKeyDescriptor])
            try store.enumerateContacts(with: request) { contact, _ in ids.append(contact.identifier) }
        } catch {
            return nil
        }
        ids.sort()
        let until = ContinuousClock.now + .seconds(10)
        let page = Self.fill(ids, after: after, limit: limit, isLate: { ContinuousClock.now >= until }) { Self.card($0, in: store) }
        return BackupContactsPage(readable: true, same: false, cards: page.cards, next: page.next, mark: mark, leftOut: page.leftOut)
    }

    /// At least one contact is looked at, so every page gets further.
    static func fill(
        _ ids: [String], after: Int64, limit: Int, isLate: () -> Bool, card: (String) -> Data?
    ) -> (cards: [BackupCard], next: Int64?, leftOut: UInt32) {
        var cards: [BackupCard] = []
        var bytes = 0
        var leftOut: UInt32 = 0
        var number = max(0, after)
        while number < Int64(ids.count) {
            let looked = cards.count + Int(leftOut)
            if looked > 0, looked >= limit || bytes >= pageBytes || isLate() { return (cards, number, leftOut) }
            number += 1
            if let data = card(ids[Int(number) - 1]), data.count <= cardLimit {
                cards.append(BackupCard(id: number, card: data))
                bytes += data.count
            } else {
                leftOut += 1
            }
        }
        return (cards, nil, leftOut)
    }

    /// Stands for the contacts as they are now.
    private static func mark(_ store: CNContactStore) -> String? {
        store.currentHistoryToken.map { Data(SHA256.hash(data: $0).prefix(16)).hex }
    }

    private static func card(_ id: String, in store: CNContactStore) -> Data? {
        let keys = [CNContactVCardSerialization.descriptorForRequiredKeys(), CNContactThumbnailImageDataKey as CNKeyDescriptor]
        guard let contact = try? store.unifiedContact(withIdentifier: id, keysToFetch: keys),
              let card = try? CNContactVCardSerialization.data(with: [contact])
        else { return nil }
        return contact.thumbnailImageData.map { withPhoto(card, $0) } ?? card
    }

    /// Apple leaves the photo out of its cards. Lines are folded at 75 characters (RFC 2426).
    static func withPhoto(_ card: Data, _ photo: Data) -> Data {
        guard let end = card.range(of: Data("END:VCARD".utf8), options: .backwards) else { return card }
        let type = photo.starts(with: [0x89, 0x50]) ? "PNG" : "JPEG"
        let line = Array("PHOTO;ENCODING=b;TYPE=\(type):\(photo.base64EncodedString())")
        var folded = String(line.prefix(75))
        for start in stride(from: 75, to: line.count, by: 74) {
            folded += "\r\n " + String(line[start..<min(start + 74, line.count)])
        }
        return card[..<end.lowerBound] + Data((folded + "\r\n").utf8) + card[end.lowerBound...]
    }
}
