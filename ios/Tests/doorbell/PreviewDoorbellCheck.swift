// SPDX-License-Identifier: GPL-3.0-or-later
import Testing
@testable import NectarLink

@MainActor
@Suite("Preview doorbell")
struct PreviewDoorbellCheck {
    @Test func eachState() async throws {
        let on = PreviewDoorbell.make(.on, pc: "pc", name: "Studio PC")
        try await eventually { on.state("pc") == .on }
        let off = PreviewDoorbell.make(.noBluetooth, pc: "pc", name: "Studio PC")
        off.activate()
        await #expect(throws: DoorbellTrouble.bluetoothOff) { try await off.setUp("pc", name: "Studio PC") }
        let waits = PreviewDoorbell.make(.waits, pc: "pc", name: "Studio PC")
        let setup = Task { try? await waits.setUp("pc", name: "Studio PC") }
        try await Task.sleep(for: .milliseconds(200))
        #expect(waits.state("pc") == .settingUp)
        setup.cancel()
    }
}
