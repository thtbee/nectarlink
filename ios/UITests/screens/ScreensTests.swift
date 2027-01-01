// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import UIKit
import XCTest

/// Every screen in every state it has, looked at and photographed. The states are made up
/// (`PreviewModel`, `ScreenStates`): there's no PC here, only what the screens do with one.
@MainActor
class ScreenCase: XCTestCase {
    var app: XCUIApplication!

    override func setUp() async throws {
        continueAfterFailure = false
    }

    /// Opens the app in a state, at a place.
    @discardableResult
    func launch(
        _ state: String = "connected", _ more: [String] = [], at place: String? = nil, look: String = "bloom-light", language: String = "en",
        textSize: String? = nil, options: [String] = []
    ) -> XCUIApplication {
        app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", state, "-nl-ui-look", look, "-AppleLanguages", "(\(language))"] + options
        if !more.isEmpty { app.launchArguments += ["-nl-ui-state", more.joined(separator: ",")] }
        if let place { app.launchArguments += ["-nl-ui-open", place] }
        if let textSize { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategory\(textSize)"] }
        app.launch()
        return app
    }

    func element(_ id: String) -> XCUIElement { app.descendants(matching: .any).matching(identifier: id).firstMatch }

    @discardableResult
    func expect(_ id: String, _ why: String = "", file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        let found = element(id)
        XCTAssertTrue(found.waitForExistence(timeout: 15), "\(id) isn't there. \(why)", file: file, line: line)
        return found
    }

    func expectText(_ text: String, file: StaticString = #filePath, line: UInt = #line) {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 15), "nothing says “\(text)”", file: file, line: line)
    }

    /// Whether the page lies on its side, or stands upright, within ten seconds, and stays so: one that
    /// turns and is turned back doesn't count.
    func isSideways(_ wanted: Bool = true) -> Bool {
        var since: Date?
        let end = Date.now.addingTimeInterval(10)
        while Date.now < end || since != nil {
            if (app.frame.width > app.frame.height) == wanted {
                if let since, Date.now.timeIntervalSince(since) > 1.5 { return true }
                since = since ?? .now
            } else {
                since = nil
            }
            Thread.sleep(forTimeInterval: 0.3)
        }
        return false
    }

    /// What iOS answered when a page asked to be turned. The app was started with `-nl-turn-notes`.
    var turnNotes: String { element("turn.notes").label }

    /// Pulls the page up until `id` can be tapped.
    func reveal(_ id: String) -> XCUIElement {
        let wanted = element(id)
        for _ in 0..<8 where !(wanted.exists && wanted.isHittable) { app.swipeUp(velocity: .slow) }
        return wanted
    }

    func picture(_ name: String, sideways: Bool = false) {
        // Whatever moves in has settled.
        Thread.sleep(forTimeInterval: 0.6)
        // On its side only the whole screen comes out right: the app's own picture is cut off.
        let shot = XCTAttachment(screenshot: sideways ? XCUIScreen.main.screenshot() : app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}

final class HomeScreensTests: ScreenCase {
    func testConnected() {
        launch("connected", ["history"])
        expect("home.pc")
        expect("home.paste")
        for tile in ["remote", "deck", "scan", "lock", "chat", "controls"] { XCTAssertTrue(expect("home.tile.\(tile)").isEnabled) }
        picture("home-connected")
        app.swipeUp()
        expect("home.timeline")
        picture("home-connected-below")
        element("home.tile.lock").tap()
    }

    func testDark() {
        launch("connected", ["history"], look: "bloom-dark")
        expect("home.pc")
        picture("home-dark")
    }

    func testGraphite() {
        launch("connected", ["history"], look: "graphite-light")
        expect("home.pc")
        picture("home-graphite")
        launch("connected", ["history"], look: "graphite-dark")
        expect("home.pc")
        picture("home-graphite-dark")
    }

    func testNoPC() {
        launch("no-pc")
        expect("home.pair")
        picture("home-no-pc")
        element("home.what_it_does").tap()
        expectText("Control your PC")
        picture("home-what-it-can-do")
    }

    func testOffline() {
        launch("offline")
        expect("home.offline")
        expect("home.wake")
        XCTAssertFalse(element("home.tile.remote").isEnabled)
        picture("home-offline")
        element("home.fix").tap()
        expect("doctor.wifi")
    }

    func testConnecting() {
        launch("connecting")
        expectText("Connecting")
        picture("home-connecting")
    }

    func testBusy() {
        launch("connected", ["busy"])
        app.swipeUp()
        expectText("Holiday.mov")
        expectText("Not enough space on Studio PC.")
        picture("home-busy")
    }

    func testTroubles() {
        launch("network-refused")
        expect("home.network_refused")
        picture("home-network-refused")
        launch("offline", ["no-wifi"])
        expect("home.no_wifi")
        XCTAssertFalse(element("home.wake").exists, "nothing reaches the PC without a network")
        picture("home-no-wifi")
        launch("pc-too-old")
        expect("home.too_old")
        picture("home-pc-too-old")
        launch("needs-pairing-again")
        expect("home.pair_again")
        XCTAssertFalse(element("home.pair").exists, "one way to pair is enough")
        picture("home-pair-again")
        launch("start-failed")
        expect("home.start_failed")
        XCTAssertFalse(element("home.pair").exists, "without a core nothing can be paired")
        picture("home-start-failed")
        launch("offline", ["removed"])
        expectText("removed this iPhone")
        XCTAssertFalse(element("home.send_files").exists, "it takes nothing from this iPhone any more")
        picture("home-removed")
    }

    func testCrashCard() {
        launch("connected", ["crash"])
        expect("home.crash.send")
        picture("home-crash")
        element("home.crash.send").tap()
        expectText("Thanks, the report is sent.")
    }

    func testLockedPC() {
        launch("connected", ["locked"])
        expect("home.tile.unlock")
        picture("home-locked")
    }

    func testChoosingAPC() {
        launch("two-pcs")
        expect("home.pc").tap()
        expect("picker.laptop")
        picture("pc-picker")
        element("picker.laptop").tap()
        expectText("Laptop is offline")
        picture("home-second-pc")
    }

    func testLargestText() {
        launch("connected", ["history", "busy"], textSize: "AccessibilityXXXL")
        expect("home.pc")
        picture("home-largest-text")
        app.swipeUp()
        picture("home-largest-text-below")
    }

    func testRightToLeft() {
        launch("connected", ["history"], language: "ar")
        expect("home.pc")
        picture("home-arabic")
        launch("connected", ["history"], language: "fa")
        expect("home.pc")
        picture("home-persian")
    }
}

final class RemoteScreensTests: ScreenCase {
    func testTouchpad() {
        launch(at: "remote")
        let pad = expect("remote.pad")
        for button in ["left", "middle", "right"] { expect("remote.button.\(button)") }
        picture("remote-touchpad")
        // A drag across it moves the PC's pointer, never this screen.
        pad.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.3)).press(
            forDuration: 0.05, thenDragTo: pad.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.7)))
        pad.tap()
        pad.twoFingerTap()
        XCTAssertTrue(element("remote.pad").exists)
    }

    func testKeyboard() {
        launch(at: "remote")
        expect("remote.pad")
        app.segmentedControls.buttons["Keyboard"].tap()
        let field = expect("remote.typing")
        expect("remote.close_keyboard")
        field.typeText("teh")
        picture("remote-keyboard")
        element("remote.key.escape").tap()
        element("remote.close_keyboard").tap()
        expect("remote.button.left", "closing the keyboard goes back to the touchpad")
    }

    func testSlides() {
        launch(at: "remote")
        expect("remote.pad")
        app.segmentedControls.buttons["Slides"].tap()
        expect("remote.slide.next").tap()
        picture("remote-slides")
        app.buttons["Start"].firstMatch.tap()
        expectText("Pause the timer")
        picture("remote-slides-running")
        app.segmentedControls.buttons["Touchpad"].tap()
    }

    func testAirMouse() {
        launch(at: "remote")
        expect("remote.pad")
        app.segmentedControls.buttons["Air mouse"].tap()
        expect("remote.air_pad")
        picture("remote-air")
    }

    func testMagnifier() {
        launch("connected", ["no-zoom"], at: "remote")
        expect("remote.zoom.in").tap()
        expectText("can't zoom right now")
        picture("remote-no-zoom")
    }

    func testGamepad() {
        launch(at: "remote")
        expect("remote.gamepad").tap()
        expect("gamepad.pad")
        Thread.sleep(forTimeInterval: 1)
        picture("gamepad", sideways: true)
        element("gamepad.hide").tap()
        expect("gamepad.show").tap()
        expect("gamepad.close").tap()
        expect("remote.pad")
        launch("connected", ["gamepad-driver"], at: "remote")
        expect("remote.gamepad").tap()
        expectText("needs a controller driver")
        picture("gamepad-driver", sideways: true)
        element("gamepad.status_close").tap()
        expect("remote.pad")
    }

    func testStates() {
        launch("offline", at: "remote")
        expect("reconnect")
        XCTAssertFalse(element("remote.button.left").isEnabled)
        picture("remote-offline")
        launch("connected", ["remote-denied"], at: "remote")
        expectText("Allow this iPhone on Studio PC")
        picture("remote-denied")
        launch("connected", ["remote-too-old"], at: "remote")
        expectText("is too old")
        picture("remote-too-old")
        launch("no-pc", at: "remote")
        expect("pair")
        picture("remote-no-pc")
    }

    func testLooks() {
        launch(at: "remote", look: "graphite-dark")
        expect("remote.pad")
        picture("remote-graphite-dark")
        launch(at: "remote", textSize: "AccessibilityXL")
        expect("remote.pad")
        picture("remote-large-text")
    }
}

final class PCScreenTests: ScreenCase {
    override func tearDown() async throws {
        XCUIDevice.shared.orientation = .portrait
    }

    func testLookingAndTouching() {
        launch()
        expect("home.tile.screen").tap()
        let picture = expect("screen.picture")
        XCTAssertTrue(element("screen.waiting").waitForNonExistence(timeout: 15), "the picture comes")
        self.picture("screen")
        picture.tap()
        element("screen.button.mode").tap()
        self.picture("screen-pointer")
        element("screen.button.keyboard").tap()
        expect("remote.typing")
        self.picture("screen-keyboard")
        element("remote.close_keyboard").tap()
        element("screen.close").tap()
        expect("home.pc")
    }

    func testChoosing() {
        launch(at: "screen")
        XCTAssertTrue(expect("screen.picture").exists && element("screen.waiting").waitForNonExistence(timeout: 15))
        element("screen.source").tap()
        expect("screen.display.2")
        picture("screen-choose")
        element("screen.display.2").tap()
        expectText("Screen 2")
        picture("screen-second")
        element("screen.menu").tap()
        app.buttons["Picture quality"].tap()
        expect("screen.height.720").tap()
        picture("screen-quality")
    }

    func testButtons() {
        launch(at: "screen")
        expect("screen.menu").tap()
        app.buttons["Choose the buttons"].tap()
        expect("screen.buttons_done")
        picture("screen-buttons")
    }

    func testSideways() {
        launch(at: "screen")
        expect("screen.picture")
        XCUIDevice.shared.orientation = .landscapeLeft
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertGreaterThan(app.frame.width, app.frame.height)
        picture("screen-sideways", sideways: true)
        element("screen.button.keyboard").tap()
        expect("remote.typing")
        picture("screen-sideways-keyboard", sideways: true)
        app.buttons["Close the keyboard"].firstMatch.tap()
        element("screen.hide_controls").tap()
        expect("screen.show_controls")
        picture("screen-sideways-bare", sideways: true)
    }

    func testStates() {
        launch("connected", ["screen-denied"], at: "screen")
        expect("screen.not_allowed")
        picture("screen-not-allowed")
        launch("connected", ["screen-failed"], at: "screen")
        expect("screen.failed")
        picture("screen-failed")
        launch("connected", ["screen-locked"], at: "screen")
        expect("screen.covered")
        picture("screen-locked")
        launch("connected", ["screen-away"], at: "screen")
        expect("screen.away")
        XCTAssertFalse(app.buttons["Try again"].exists, "there's nothing to press")
        XCTAssertFalse(element("screen.source").isEnabled, "the PC isn't asked for its windows either")
        picture("screen-away")
        launch("connected", ["screen-away"], at: "screen", language: "fa")
        expect("screen.away")
        picture("screen-away-persian")
        launch(at: "screen-window")
        expect("screen.picture")
        picture("screen-window")
        launch("offline", at: "screen")
        expect("reconnect")
        picture("screen-offline")
        launch("connected", at: "screen", look: "graphite-dark", textSize: "AccessibilityXL")
        expect("screen.picture")
        picture("screen-graphite-large-text")
    }
}

final class BluetoothScreenTests: ScreenCase {
    func testEveryState() {
        launch(at: "pc")
        reveal("pc_page.bluetooth").tap()
        expect("bluetooth.steps")
        picture("bluetooth-off")
        for (state, id) in [("bridge-setup", "bluetooth.wait"), ("bridge-blocked", "bluetooth.blocked"), ("bridge-on", "bluetooth.works")] {
            launch("connected", [state], at: "bluetooth")
            expect(id)
            picture("bluetooth-\(state.dropFirst(7))")
        }
    }
}

final class DoorbellScreenTests: ScreenCase {
    func testEveryState() {
        launch(at: "doorbell")
        expect("doorbell.set_up")
        picture("doorbell-off")

        launch("connected", ["doorbell-setup"], at: "doorbell")
        expect("doorbell.set_up").tap()
        picture("doorbell-setup")
        XCTAssertFalse(element("doorbell.trouble").exists || element("doorbell.on").exists)

        launch("connected", ["doorbell-no-bluetooth"], at: "doorbell")
        expect("doorbell.set_up").tap()
        expect("doorbell.trouble")
        expectText("Turn on Bluetooth on Studio PC")
        picture("doorbell-error")

        launch("connected", ["doorbell-on"], at: "doorbell")
        expect("doorbell.on")
        XCTAssertFalse(element("doorbell.set_up").exists)
        picture("doorbell-on")
        reveal("doorbell.turn_off").tap()
        expectText("Stop Studio PC from waking NectarLink?")
        picture("doorbell-turn-off")
    }

    func testDarkAndLargestText() {
        launch("connected", ["doorbell-on"], at: "doorbell", look: "bloom-dark")
        expect("doorbell.on")
        picture("doorbell-dark")
        launch("connected", ["doorbell-on"], at: "doorbell", textSize: "AccessibilityXXXL")
        expect("doorbell.on")
        picture("doorbell-largest")
        _ = reveal("doorbell.turn_off")
        picture("doorbell-largest-below")
    }
}

final class WatchScreenTests: ScreenCase {
    func testStream() {
        launch("connected", ["two-players"], at: "watch")
        expect("watch.play")
        expectText("A talk about bees")
        picture("watch")
        // They go by themselves after a while; a tap on the picture brings them back.
        if !element("watch.close").waitForExistence(timeout: 1) { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)).tap() }
        expect("watch.close").tap()
        expect("home.pc")
    }
}

final class DeskScreensTests: ScreenCase {
    override func tearDown() async throws {
        XCUIDevice.shared.orientation = .portrait
    }

    func testClockAndControls() {
        launch("connected", ["desk-tasks"])
        reveal("home.tile.desk").tap()
        expect("desk.time")
        expect("desk.tasks")
        picture("desk")
        element("desk.time").tap()
        expect("desk.tray")
        picture("desk-controls")
        element("desk.style").tap()
        expect("desk.dims")
        picture("desk-customize")
        app.swipeDown(velocity: .fast)
        element("desk.time").tap()
        if !element("desk.leave").waitForExistence(timeout: 3) { element("desk.time").tap() }
        expect("desk.leave").tap()
        expect("home.pc")
        // As light as before the clock.
        picture("desk-left")
    }

    func testTasks() {
        launch(at: "desk")
        expect("desk.time").tap()
        expect("desk.tasks").tap()
        let field = expect("desk.add")
        field.tap()
        field.typeText("Buy milk\n")
        expectText("Buy milk")
        picture("desk-tasks")
        app.buttons["Buy milk"].firstMatch.tap()
        expect("desk.remind").tap()
        picture("desk-task")
        expect("desk.save").tap()
    }

    func testSidewaysAndNight() {
        launch("connected", ["desk-tasks"], at: "desk")
        expect("desk.time")
        XCUIDevice.shared.orientation = .landscapeLeft
        Thread.sleep(forTimeInterval: 1.5)
        picture("desk-sideways", sideways: true)
        expect("desk.time").tap()
        expect("desk.tray")
        picture("desk-sideways-controls", sideways: true)
        XCUIDevice.shared.orientation = .portrait
        launch("connected", ["desk-tasks", "desk-night"], at: "desk")
        expect("desk.time")
        Thread.sleep(forTimeInterval: 1.5)
        picture("desk-night")
        launch("connected", ["desk-due"], at: "desk", look: "graphite-light")
        expect("desk.reminder")
        picture("desk-reminder")
        element("desk.reminder.done").tap()
        XCTAssertTrue(element("desk.reminder").waitForNonExistence(timeout: 5))
        launch("offline", at: "desk")
        expect("desk.time").tap()
        expect("desk.wake")
        picture("desk-offline")
    }
}

final class DeckScreensTests: ScreenCase {
    override func tearDown() async throws {
        XCUIDevice.shared.orientation = .portrait
    }

    func testUprightAndSideways() {
        launch("connected", ["big-deck"], at: "deck", options: ["-nl-turn-notes"])
        expect("deck.tile.t0").tap()
        picture("deck")
        XCUIDevice.shared.orientation = .landscapeLeft
        let turned = isSideways()
        XCTAssertTrue(turned, "Deck turns with the iPhone. What iOS said: \(turned ? "" : turnNotes)")
        picture("deck-sideways", sideways: true)
        XCUIDevice.shared.orientation = .portrait
        Thread.sleep(forTimeInterval: 1)
        app.buttons["Work"].firstMatch.tap()
        expect("deck.tile.w1")
        picture("deck-second-page")
    }

    func testShutDownAsks() {
        launch("connected", ["big-deck"], at: "deck")
        expect("deck.tile.t0")
        reveal("deck.tile.t12").tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 5))
        picture("deck-shut-down")
        app.alerts.buttons["Cancel"].tap()
    }

    func testStates() {
        launch("connected", ["no-deck"], at: "deck")
        expectText("Set up your Deck on the PC.")
        picture("deck-empty")
        launch("offline", ["big-deck"], at: "deck")
        XCTAssertFalse(expect("deck.tile.t0").isEnabled)
        picture("deck-offline")
        launch("connected", ["big-deck", "commands-off"], at: "deck")
        expect("deck.tile.t0")
        reveal("deck.tile.t11").tap()
        expect("deck.commands_off")
        picture("deck-commands-off")
        launch("connected", ["remote-denied"], at: "deck")
        expectText("Allow this iPhone on Studio PC")
        picture("deck-denied")
    }

    func testDark() {
        launch("connected", ["big-deck"], at: "deck", look: "bloom-dark")
        expect("deck.tile.t0")
        picture("deck-dark")
    }
}

final class PcScreensTests: ScreenCase {
    func testControls() {
        launch("connected", ["two-players"], at: "controls")
        expect("controls.volume")
        picture("controls")
        reveal("controls.shutDown").tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 5))
        picture("controls-shut-down")
        app.alerts.buttons["Cancel"].tap()
        picture("controls-below")
    }

    func testWaitingNotesOnTheTimeline() {
        launch("offline", ["chat-waiting"], at: "timeline")
        expectText("Waiting for Studio PC")
        expectText("Not sent")
        picture("timeline-waiting")
    }

    func testOutputs() {
        launch("connected", ["outputs"], at: "controls")
        expect("controls.output").tap()
        expect("outputs.speakers.volume")
        XCTAssertTrue(element("outputs.speakers").isSelected)
        XCTAssertFalse(element("outputs.display.volume").exists)
        picture("outputs")
        element("outputs.headphones").tap()
        expectSelected("outputs.headphones")
        element("outputs.headphones.mute").tap()
        picture("outputs-headphones")
        launch("connected", ["outputs-refused"], at: "controls", look: "graphite-dark")
        expect("controls.output").tap()
        expect("outputs.headphones.volume")
        element("outputs.headphones").tap()
        expectText("couldn't switch to that output")
        XCTAssertTrue(element("outputs.speakers").isSelected)
        picture("outputs-refused")
    }

    /// With an older PC, over the Deck, and at the largest text.
    func testOutputsElsewhere() {
        launch("connected", ["outputs-old", "big-deck"], at: "deck", look: "graphite-light")
        picture("outputs-deck")
        expect("volume.outputs").tap()
        XCTAssertTrue(expect("outputs.speakers").isSelected)
        XCTAssertFalse(element("outputs.speakers.volume").exists)
        picture("outputs-old")
        launch("connected", ["outputs"], at: "controls", look: "bloom-dark", textSize: "AccessibilityXXXL")
        reveal("controls.output").tap()
        expect("outputs.headphones.volume")
        picture("outputs-largest")
        launch("connected", at: "controls")
        expect("controls.volume")
        XCTAssertFalse(element("controls.output").exists, "one output needs no list")
    }

    private func expectSelected(_ id: String) {
        let selected = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: element(id))
        wait(for: [selected], timeout: 10)
    }

    func testControlsOffline() {
        launch("offline", at: "controls")
        expect("reconnect")
        picture("controls-offline")
    }

    func testControlsMutedAndNone() {
        launch("connected", ["muted"], at: "controls")
        expect("controls.mute")
        picture("controls-muted")
        launch("connected", ["nothing-offered"], at: "controls")
        expectText("offers nothing to control yet")
        picture("controls-none")
    }

    func testPage() {
        launch(at: "pc")
        expect("pc_page.path")
        expect("pc_page.toggle.files")
        picture("pc-page")
        reveal("pc_page.unpair").tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 5))
        picture("pc-page-unpair")
        launch("offline", at: "pc")
        expect("pc_page.seen")
        picture("pc-page-offline")
        launch("pc-too-old", at: "pc")
        expect("pc_page.too_old")
        picture("pc-page-too-old")
    }
}

final class HistoryScreensTests: ScreenCase {
    func testTimeline() {
        launch("connected", ["history"], at: "timeline")
        expectText("Meeting moved to 15:30")
        XCTAssertFalse(app.staticTexts["Passw0rd!2026"].exists, "a password is hidden until it's tapped")
        picture("timeline")
        element("timeline.entry.8").tap()
        expectText("Passw0rd!2026")
        element("timeline.kind.links").tap()
        expectText("nectarlink.org")
        XCTAssertTrue(element("timeline.entry.9").waitForNonExistence(timeout: 5))
        picture("timeline-links")
    }

    func testTimelineEmpty() {
        launch(at: "timeline")
        expect("timeline.empty")
        XCTAssertFalse(element("timeline.kind.all").exists)
        picture("timeline-empty")
    }

    func testClipboard() {
        launch("connected", ["history"], at: "clipboard")
        expect("clip.c0")
        XCTAssertFalse(app.staticTexts["Passw0rd!2026"].exists)
        picture("clipboard")
        element("clip.c1").tap()
        expectText("Copied")
        // The Paste button is the system's own: it has to be readable on our dark colors too.
        for look in ["bloom-dark", "graphite-dark"] {
            launch("connected", ["history"], at: "clipboard", look: look)
            expect("clip.c0")
            picture("clipboard-\(look)")
        }
    }

    func testClipboardEmptyAndOff() {
        launch(at: "clipboard")
        expectText("Copied text from your PC shows here.")
        picture("clipboard-empty")
        launch("connected", ["history-off"], at: "clipboard")
        expect("clipboard.turn_on")
        picture("clipboard-off")
        element("clipboard.turn_on").tap()
        expectText("Copied text from your PC shows here.")
    }

    func testChat() {
        launch("connected", ["history"], at: "chat")
        expect("chat.note-n3")
        picture("chat")
        let field = expect("chat.field")
        field.tap()
        field.typeText("See you at six")
        element("chat.send").tap()
        expectText("See you at six")
        picture("chat-written")
    }

    func testChatEmptyAndOffline() {
        launch(at: "chat")
        expect("chat.empty")
        picture("chat-empty")
        launch("offline", ["history"], at: "chat")
        expect("chat.offline")
        let field = expect("chat.field")
        field.tap()
        field.typeText("For later")
        element("chat.send").tap()
        // Said on the note itself: the core has it, and sends it when the PC is back.
        expectText("Waiting for Studio PC")
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'For later' AND label CONTAINS 'Waiting for'")).firstMatch.waitForExistence(timeout: 10))
        picture("chat-offline")
    }

    func testChatWhatWaits() {
        launch("offline", ["chat-waiting"], at: "chat")
        expect("chat.note-w3")
        expectText("Not sent")
        picture("chat-waiting")
        // One of several files, while none of them went.
        expect("chat.cancel_file.1").tap()
        XCTAssertTrue(element("chat.cancel_file.2").waitForNonExistence(timeout: 10))
        expectText("Garden 3.heic")
        // A note that couldn't go waits again.
        element("chat.retry").tap()
        XCTAssertTrue(element("chat.retry").waitForNonExistence(timeout: 10))
        picture("chat-waiting-after")
        launch("offline", ["chat-waiting"], at: "chat", look: "graphite-dark")
        expect("chat.note-w3")
        picture("chat-waiting-graphite")
    }

    func testRightToLeft() {
        launch("connected", ["history"], at: "chat", language: "ar")
        expect("chat.note-n3")
        picture("chat-arabic")
        launch("connected", ["history"], at: "timeline", language: "ar")
        expect("timeline.entry.9")
        picture("timeline-arabic")
        launch("connected", ["history"], at: "timeline", language: "fa")
        expect("timeline.entry.9")
        picture("timeline-persian")
        launch(at: "settings", language: "fa")
        expect("settings.pc.studio-pc")
        picture("settings-persian")
    }
}

final class SettingsScreensTests: ScreenCase {
    func testSettings() {
        launch(at: "settings")
        expect("settings.pc.studio-pc")
        picture("settings")
        app.swipeUp()
        picture("settings-below")
        launch(at: "settings", look: "graphite-light")
        expect("settings.pc.studio-pc")
        picture("settings-graphite")
        for look in ["bloom-dark", "graphite-dark"] {
            launch(at: "settings", look: look)
            expect("settings.pc.studio-pc")
            picture("settings-\(look)")
        }
    }

    func testPages() {
        for (place, id) in [
            ("connection", "connection.mobile"), ("files", "files.clear"), ("shortcuts", "shortcuts.link"), ("about", "about.source"),
        ] {
            launch(at: place)
            _ = reveal(id)
            XCTAssertTrue(element(id).exists, "\(place) has no \(id)")
            app.swipeDown()
            picture("settings-\(place)")
        }
        launch(at: "appearance")
        expectText("Graphite")
        picture("settings-appearance")
        launch(at: "help")
        expectText("asleep")
        picture("settings-help")
        launch(at: "licences")
        expectText("GNU General Public License")
        picture("settings-licences")
    }

    func testDoctor() {
        launch(at: "doctor")
        expect("doctor.all_fine")
        picture("doctor-fine")
        launch("network-refused", at: "doctor")
        expectText("Open Settings")
        picture("doctor-refused")
        launch("offline", at: "doctor")
        expect("doctor.found")
        picture("doctor-looking")
        expectText("isn't on this network")
        picture("doctor-not-found")
        launch("pc-too-old", at: "doctor")
        expectText("Update NectarLink on Studio PC")
        picture("doctor-too-old")
        launch("no-pc", at: "doctor")
        expectText("No PC is paired yet.")
        picture("doctor-no-pc")
    }

    func testReport() {
        launch(at: "report")
        expect("report.area.files").tap()
        picture("report-write")
        reveal("report.next").tap()
        expect("report.preview")
        picture("report-read")
        reveal("report.send").tap()
        expect("report.done")
        expectText("1234")
        XCTAssertFalse(element("report.send").exists, "it went: there's nothing to send again")
        picture("report-sent")
    }

    func testYourReports() {
        launch(at: "reports")
        expect("reports.empty")
        picture("reports-empty")
        launch("connected", ["reports"], at: "reports")
        expectText("Does it also happen over a cable?")
        picture("reports")
        launch("connected", ["reports-offline"], at: "reports")
        expectText("couldn't be loaded")
        picture("reports-offline")
    }
}

/// Every page once at the largest text and once in the other look: nothing cut off, nothing lost.
final class ScreensLooksTests: ScreenCase {
    private static let places: [(place: String, state: [String], shows: String)] = [
        ("timeline", ["history"], "timeline.entry.9"), ("clipboard", ["history"], "clip.c0"), ("chat", ["history"], "chat.note-n3"),
        ("deck", ["big-deck"], "deck.tile.t0"), ("controls", ["two-players"], "controls.volume"), ("pc", [], "pc_page.path"),
        ("settings", [], "settings.pc.studio-pc"), ("doctor", [], "doctor.all_fine"), ("report", [], "report.area.files"),
        ("reports", ["reports"], ""), ("help", [], ""), ("shortcuts", [], ""), ("about", [], "about.version"),
        ("bluetooth", ["bridge-on"], ""), ("connection", [], "connection.mobile"),
    ]

    private func pictures(_ name: String, look: String, language: String = "en", textSize: String? = nil) {
        for item in Self.places {
            launch("connected", item.state, at: item.place, look: look, language: language, textSize: textSize)
            if item.shows.isEmpty { Thread.sleep(forTimeInterval: 1) } else { expect(item.shows) }
            picture("\(name)-\(item.place)")
        }
    }

    func testLargestText() { pictures("largest", look: "bloom-light", textSize: "AccessibilityXXXL") }
    func testGraphite() { pictures("graphite", look: "graphite-light") }
    func testBloomDark() { pictures("dark", look: "bloom-dark") }
    func testGraphiteDark() { pictures("graphite-dark", look: "graphite-dark") }
    /// Long words, at the usual size of text.
    func testGerman() { pictures("german", look: "bloom-light", language: "de") }

    /// With something copied, the Paste button is one people can press.
    func testSomethingToPaste() {
        UIPasteboard.general.string = "nectarlink.org"
        addTeardownBlock { @MainActor in UIPasteboard.general.items = [] }
        for look in ["bloom-light", "bloom-dark", "graphite-light", "graphite-dark"] {
            launch(look: look)
            expect("home.paste")
            picture("home-paste-\(look)")
        }
    }
}

/// Apple's own check of what VoiceOver gets and how large the targets are.
final class ScreensAuditTests: ScreenCase {
    private func audit(_ place: String?, _ more: [String] = [], shows id: String) throws {
        launch("connected", more, at: place)
        expect(id)
        try app.performAccessibilityAudit(for: [.sufficientElementDescription, .hitRegion, .trait]) { issue in
            // What Apple draws itself (bars, the paste button) isn't ours to change.
            guard let element = issue.element else { return true }
            return [.navigationBar, .tabBar, .searchField, .switch, .slider].contains(element.elementType)
        }
    }

    func testHome() throws { try audit(nil, ["history"], shows: "home.pc") }
    func testControls() throws { try audit("controls", shows: "controls.volume") }
    func testDeck() throws { try audit("deck", ["big-deck"], shows: "deck.tile.t0") }
    func testRemote() throws { try audit("remote", shows: "remote.pad") }
    func testSettings() throws { try audit("settings", shows: "settings.pc.studio-pc") }
    func testDoctor() throws { try audit("doctor", shows: "doctor.wifi") }
    func testClipboard() throws { try audit("clipboard", ["history"], shows: "clip.c0") }
}
