// SPDX-License-Identifier: GPL-3.0-or-later
import XCTest

/// The webcam in each state, with a made-up camera: the simulator has none.
final class WebcamScreenTests: ScreenCase {
    private func open(_ state: String, look: String = "bloom-light", textSize: String? = nil) {
        app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-webcam", state, "-nl-ui-look", look, "-AppleLanguages", "(en)"]
        if let textSize { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategory\(textSize)"] }
        app.launch()
    }

    func testStartControlsAndStop() {
        open("ready")
        expect("webcam.start")
        picture("webcam-ready")
        element("webcam.start").tap()
        expectText("Live on Studio PC")
        picture("webcam-live")
        XCTAssertTrue(reveal("webcam.torch").waitForExistence(timeout: 5))
        picture("webcam-live-controls")
        app.swipeDown()
        app.navigationBars.buttons.firstMatch.tap()
        expect("webcam.notice")
        picture("webcam-on-home")
        app.buttons["Stop webcam"].firstMatch.tap()
        XCTAssertTrue(element("webcam.notice").waitForNonExistence(timeout: 10))
    }

    func testAPCThatAsks() {
        open("asked")
        expect("webcam.asked")
        picture("webcam-asked")
        element("webcam.no").tap()
        XCTAssertTrue(element("webcam.asked").waitForNonExistence(timeout: 10))
        expect("webcam.start")
    }

    func testAsksInTheDarkAndLarge() {
        open("asked", look: "graphite-dark", textSize: "AccessibilityXXXL")
        expect("webcam.asked")
        picture("webcam-asked-large")
    }

    func testWarm() {
        open("warm", look: "bloom-dark")
        expect("webcam.warm")
        expectText("1080p, 24 pictures a second")
        picture("webcam-warm")
    }

    func testAnotherAppHasTheCamera() {
        open("taken")
        expectText("Another app is using the camera.")
        picture("webcam-taken")
    }

    func testRefused() {
        open("refused")
        expect("webcam.ended")
        XCTAssertTrue(app.buttons["Open Settings"].exists)
        picture("webcam-refused")
    }

    /// Untouched, the screen goes dark; a tap brings it back.
    func testTheScreenRests() {
        open("rest")
        XCTAssertTrue(element("webcam.rest").waitForExistence(timeout: 30))
        picture("webcam-rest")
        element("webcam.rest").tap()
        XCTAssertTrue(element("webcam.rest").waitForNonExistence(timeout: 10))
        XCTAssertTrue(element("webcam.stop").exists)
    }

    func testSideways() {
        XCUIDevice.shared.orientation = .landscapeLeft
        addTeardownBlock { @MainActor in XCUIDevice.shared.orientation = .portrait }
        open("ready")
        expect("webcam.start").tap()
        expectText("Live on Studio PC")
        picture("webcam-sideways", sideways: true)
    }
}
