// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// Sound in both directions and the recorder, with a made-up microphone and speaker.
final class SoundScreenTests: ScreenCase {
    private func open(_ state: String, at place: String? = nil, look: String = "bloom-light", textSize: String? = nil) {
        app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-sound", state, "-nl-ui-look", look, "-AppleLanguages", "(en)"]
        if let place { app.launchArguments += ["-nl-ui-open", place] }
        if let textSize { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategory\(textSize)"] }
        app.launch()
    }

    func testBothDirections() {
        open("ready")
        expect("speaker.start")
        picture("sound-ready")
        element("speaker.start").tap()
        expect("speaker.stop")
        reveal("mic.start").tap()
        expectText("Studio PC hears your microphone")
        picture("sound-on")
        app.swipeDown()
        app.navigationBars.buttons.firstMatch.tap()
        expect("mic.notice")
        expect("speaker.notice")
        picture("sound-on-home")
        for _ in 0..<2 { app.buttons["Stop"].firstMatch.tap() }
        XCTAssertTrue(element("speaker.notice").waitForNonExistence(timeout: 10))
    }

    func testAPCThatAsks() {
        open("asked")
        expect("mic.asked")
        picture("sound-asked")
        element("mic.no").tap()
        XCTAssertTrue(element("mic.asked").waitForNonExistence(timeout: 10))
        open("asked", look: "graphite-dark", textSize: "AccessibilityXXXL")
        expect("mic.asked")
        picture("sound-asked-large")
    }

    func testRefused() {
        open("refused", look: "bloom-dark")
        reveal("mic.start").tap()
        expectText("Allow the microphone")
        XCTAssertTrue(app.buttons["Open Settings"].exists)
        picture("sound-refused")
    }

    func testRecording() {
        open("ready", at: "recorder")
        expect("recorder.empty")
        picture("recorder-empty")
        element("recorder.start").tap()
        expect("recorder.pause")
        element("recorder.mark").tap()
        expectText("Marker 1")
        picture("recorder-on")
        element("recorder.pause").tap()
        expect("recorder.go_on")
        picture("recorder-paused")
        element("recorder.stop").tap()
        expect("recorder.item")
        expect("recorder.start")
        picture("recorder-done")
    }

    func testRecordings() {
        open("recordings", at: "recorder")
        expect("recorder.item")
        expectText("Waiting for Studio PC")
        picture("recorder-list")
        element("recorder.more").tap()
        app.buttons["Delete"].firstMatch.tap()
        expect("recorder.undo")
        picture("recorder-deleted")
        app.buttons["Undo"].firstMatch.tap()
        XCTAssertTrue(element("recorder.undo").waitForNonExistence(timeout: 5))
        for (look, size) in [("bloom-dark", nil), ("graphite-dark", nil), ("graphite-light", "AccessibilityXXXL")] as [(String, String?)] {
            open("recordings", at: "recorder", look: look, textSize: size)
            expect("recorder.start")
            picture("recorder-\(look)" + (size == nil ? "" : "-large"))
        }
    }
}
