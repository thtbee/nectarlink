// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AccessorySetupKit
import CoreBluetooth
import Foundation
import os
import UIKit

/// The doorbell's Bluetooth, by iOS. The PC is chosen in iOS's own list (AccessorySetupKit):
/// only for accessories set up that way does iOS start an app again that it had stopped.
///
/// Everything runs on the main queue, which is why the callbacks may be taken as the main
/// actor's.
@MainActor
final class AccessoryRadio: NSObject, DoorbellRadio {
    static let service = CBUUID(string: "897A1EC5-CD77-489F-BD2E-103751A0E779")
    static let ring = CBUUID(string: "8785472E-418D-4A40-9B58-FB6B884B0AF1")
    static let hello = CBUUID(string: "345ADFFC-753D-4349-9086-27E32313C8E3")
    /// iOS finds what it keeps for the app by this name: never change it.
    private static let restored = "app.nectarlink.doorbell"
    /// How long iOS's list may stay open: the PC can be found for three minutes.
    private static let choosing = Duration.seconds(180)
    private static let log = Logger(subsystem: "app.nectarlink", category: "doorbell")

    var heard: (@MainActor (DoorbellSignal) -> Void)?

    private var session: ASAccessorySession?
    private var central: CBCentralManager?
    private var isActive = false
    private var whenActive: [CheckedContinuation<Bool, Never>] = []
    private var accessories: [UUID: ASAccessory] = [:]
    /// The PCs to be connected with, and what iOS gave for each. Kept here, or iOS drops them.
    private var wanted: Set<UUID> = []
    private var peripherals: [UUID: CBPeripheral] = [:]
    private var choice: (chosen: UUID?, done: CheckedContinuation<UUID?, Never>)?
    private var hellos: [UUID: CheckedContinuation<Bool, Never>] = [:]

    // MARK: DoorbellRadio

    func start() {
        guard session == nil else { return }
        let session = ASAccessorySession()
        self.session = session
        session.activate(on: .main) { [weak self] event in
            nonisolated(unsafe) let event = event
            MainActor.assumeIsolated { self?.note(event) }
        }
    }

    func choose(pcName: String) async throws(DoorbellTrouble) -> UUID {
        guard choice == nil, let session, await activated() else { throw .notFound }
        await removeLeftOvers(session)
        let what = ASDiscoveryDescriptor()
        what.bluetoothServiceUUID = Self.service
        what.supportedOptions = [.bluetoothPairingLE]
        let picture = UIImage(systemName: "desktopcomputer") ?? UIImage()
        let item = ASPickerDisplayItem(name: pcName, productImage: picture, descriptor: what)
        // Ended below, or it would close a later list.
        let patience = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.choosing)) != nil else { return }
            self?.chose()
        }
        let chosen = await withCheckedContinuation { done in
            choice = (nil, done)
            session.showPicker(for: [item]) { [weak self] error in
                guard let error else { return }
                let text = error.localizedDescription
                Task { @MainActor in
                    Self.log.error("iOS can't show its list: \(text, privacy: .public)")
                    self?.chose()
                }
            }
        }
        patience.cancel()
        guard let chosen else { throw .cancelled }
        return chosen
    }

    func connect(_ pc: UUID) {
        wanted.insert(pc)
        guard let central else {
            // iOS asks nothing here: the accessory it was set up as stands for the permission.
            central = CBCentralManager(delegate: self, queue: .main, options: [
                CBCentralManagerOptionRestoreIdentifierKey: Self.restored,
                CBCentralManagerOptionShowPowerAlertKey: false,
            ])
            return
        }
        if central.state == .poweredOn { reach(pc, central) }
    }

    func say(_ hello: Data, to pc: UUID) async -> Bool {
        guard hellos[pc] == nil, let peripheral = peripherals[pc], peripheral.state == .connected,
              let characteristic = peripheral.characteristic(Self.hello) else { return false }
        return await withCheckedContinuation { done in
            hellos[pc] = done
            peripheral.writeValue(hello, for: characteristic, type: .withResponse)
        }
    }

    func forget(_ pc: UUID) {
        wanted.remove(pc)
        said(pc, false)
        if let peripheral = peripherals.removeValue(forKey: pc) { central?.cancelPeripheralConnection(peripheral) }
        if let accessory = accessories.removeValue(forKey: pc) { remove(accessory) }
    }

    // MARK: iOS's list

    private func remove(_ accessory: ASAccessory) {
        session?.removeAccessory(accessory) { error in
            guard let text = error?.localizedDescription else { return }
            Self.log.error("iOS keeps the PC in its list: \(text, privacy: .public)")
        }
    }

    /// PCs whose doorbell ended before iOS said what it has, or that the user kept when iOS
    /// asked. iOS may ask again, so it's done here, where the user sets one up, and not
    /// whenever the app starts.
    private func removeLeftOvers(_ session: ASAccessorySession) async {
        for accessory in session.accessories {
            guard let id = accessory.bluetoothIdentifier, !wanted.contains(id) else { continue }
            accessories[id] = nil
            await withCheckedContinuation { done in
                session.removeAccessory(accessory) { error in
                    if let text = error?.localizedDescription {
                        Self.log.error("iOS keeps a PC from before in its list: \(text, privacy: .public)")
                    }
                    done.resume()
                }
            }
        }
    }

    private func activated() async -> Bool {
        if isActive { return true }
        return await withCheckedContinuation { whenActive.append($0) }
    }

    private func activationEnded(_ worked: Bool) {
        isActive = worked
        let waiting = whenActive
        whenActive = []
        waiting.forEach { $0.resume(returning: worked) }
    }

    private func chose() {
        guard let (chosen, done) = choice else { return }
        choice = nil
        done.resume(returning: chosen)
    }

    private func note(_ event: ASAccessoryEvent) {
        switch event.eventType {
        case .activated:
            for accessory in session?.accessories ?? [] {
                if let id = accessory.bluetoothIdentifier { accessories[id] = accessory }
            }
            activationEnded(true)
        case .invalidated:
            session = nil
            activationEnded(false)
            chose()
        case .accessoryAdded, .accessoryChanged:
            guard let accessory = event.accessory, let id = accessory.bluetoothIdentifier else { return }
            accessories[id] = accessory
            if event.eventType == .accessoryAdded { choice?.chosen = id }
        case .accessoryRemoved:
            guard let id = event.accessory?.bluetoothIdentifier, accessories.removeValue(forKey: id) != nil else { return }
            heard?(.takenAway(id))
        case .pickerDidDismiss: chose()
        default: break
        }
    }

    // MARK: The connection

    /// Stands until the PC is in reach, however long that takes, and wakes the app then.
    private func reach(_ pc: UUID, _ central: CBCentralManager) {
        guard let peripheral = peripherals[pc] ?? central.retrievePeripherals(withIdentifiers: [pc]).first else {
            Self.log.error("iOS doesn't know the PC any more")
            return
        }
        peripherals[pc] = peripheral
        peripheral.delegate = self
        switch peripheral.state {
        case .connected: listen(peripheral)
        case .connecting: break
        default: central.connect(peripheral)
        }
    }

    /// Finds the service and turns the rings on; `ready` follows.
    private func listen(_ peripheral: CBPeripheral) {
        if let ring = peripheral.characteristic(Self.ring), peripheral.characteristic(Self.hello) != nil {
            if ring.isNotifying { heard?(.ready(peripheral.identifier)) } else { peripheral.setNotifyValue(true, for: ring) }
        } else {
            peripheral.discoverServices([Self.service])
        }
    }

    private func said(_ pc: UUID, _ known: Bool) {
        hellos.removeValue(forKey: pc)?.resume(returning: known)
    }
}

private extension CBPeripheral {
    @MainActor func characteristic(_ id: CBUUID) -> CBCharacteristic? {
        services?.first { $0.uuid == AccessoryRadio.service }?.characteristics?.first { $0.uuid == id }
    }
}

extension AccessoryRadio: @preconcurrency CBCentralManagerDelegate {
    /// iOS started the app for one of these, or it comes back after iOS had stopped it.
    func centralManager(_ central: CBCentralManager, willRestoreState state: [String: Any]) {
        for peripheral in state[CBCentralManagerRestoredStatePeripheralsKey] as? [CBPeripheral] ?? [] {
            peripherals[peripheral.identifier] = peripheral
            peripheral.delegate = self
        }
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        guard central.state == .poweredOn else {
            // Off, it lost every connection without a word.
            for pc in hellos.keys { said(pc, false) }
            return
        }
        for pc in wanted { reach(pc, central) }
        // Left over from a doorbell that ended meanwhile.
        for (id, peripheral) in peripherals where !wanted.contains(id) {
            central.cancelPeripheralConnection(peripheral)
            peripherals[id] = nil
        }
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        listen(peripheral)
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        lost(peripheral, central)
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        lost(peripheral, central)
    }

    private func lost(_ peripheral: CBPeripheral, _ central: CBCentralManager) {
        said(peripheral.identifier, false)
        guard wanted.contains(peripheral.identifier) else { return }
        central.connect(peripheral)
    }
}

extension AccessoryRadio: @preconcurrency CBPeripheralDelegate {
    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        guard let service = peripheral.services?.first(where: { $0.uuid == Self.service }) else {
            // NectarLink on the PC isn't running: iOS says when its service is there.
            return
        }
        peripheral.discoverCharacteristics([Self.ring, Self.hello], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        guard peripheral.characteristic(Self.ring) != nil, peripheral.characteristic(Self.hello) != nil else { return }
        listen(peripheral)
    }

    /// NectarLink on the PC started again, or ended.
    func peripheral(_ peripheral: CBPeripheral, didModifyServices invalidatedServices: [CBService]) {
        said(peripheral.identifier, false)
        peripheral.discoverServices([Self.service])
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateNotificationStateFor characteristic: CBCharacteristic, error: Error?) {
        guard characteristic.uuid == Self.ring else { return }
        if let error {
            Self.log.error("the PC gives no rings: \(error.localizedDescription, privacy: .public)")
        } else if characteristic.isNotifying {
            heard?(.ready(peripheral.identifier))
        }
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        guard error == nil, characteristic.uuid == Self.ring, let ring = characteristic.value else { return }
        heard?(.ring(peripheral.identifier, ring))
    }

    func peripheral(_ peripheral: CBPeripheral, didWriteValueFor characteristic: CBCharacteristic, error: Error?) {
        guard characteristic.uuid == Self.hello else { return }
        said(peripheral.identifier, error == nil)
    }
}
