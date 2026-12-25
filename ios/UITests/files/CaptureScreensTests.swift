// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// A PC asks for a photo or a scan. A made-up picture stands in for the camera.
final class CaptureScreensTests: ScreenCase {
    private func ask(_ state: String) {
        app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-capture", state, "-nl-ui-look", "bloom-light"]
        app.launch()
    }

    func testAPhoto() {
        ask("photo")
        expect("capture.use").tap()
        expect("capture.sent")
        picture("capture-sent")
        XCTAssertTrue(element("capture.sent").waitForNonExistence(timeout: 10))
    }

    func testAScanOfThreePages() {
        ask("scan")
        expect("capture.use").tap()
        expectText("All 3 pages follow as a PDF.")
        picture("capture-pages")
    }

    func testAPictureThatDidntArrive() {
        ask("failed")
        expect("capture.use").tap()
        expect("capture.failed")
        picture("capture-failed")
        expect("capture.as_file").tap()
        XCTAssertTrue(element("capture.failed").waitForNonExistence(timeout: 5))
    }

    func testWithoutTheCamera() {
        ask("refused")
        expect("capture.refused")
        picture("capture-refused")
    }
}
