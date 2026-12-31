// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Testing
@testable import NectarlinkShared

@Suite struct ControlNotesTests {
    let notes = ControlNotes(group: FileManager.default.temporaryDirectory.appending(path: "notes-\(UUID().uuidString)", directoryHint: .isDirectory))

    @Test func aFailureIsSaidForAMomentOnly() {
        let now = Date(timeIntervalSince1970: 1000)
        notes.write("Studio PC didn't answer.", control: "lock", now: now)
        #expect(notes.read(control: "lock", now: now + 5) == "Studio PC didn't answer.")
        #expect(notes.read(control: "wake", now: now + 5) == nil)
        #expect(notes.read(control: "lock", now: now + 21) == nil)
        #expect(notes.read(control: "lock", now: now - 5) == nil)
    }

    @Test func whatWorksClearsIt() {
        notes.write("No.", control: "ring")
        notes.write(nil, control: "ring")
        #expect(notes.read(control: "ring") == nil)
        notes.write(nil, control: "ring")
    }
}
