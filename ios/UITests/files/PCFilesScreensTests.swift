// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// A PC's shared folders, with a made-up PC behind them.
final class PCFilesScreensTests: ScreenCase {
    private func line(_ id: String, _ name: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@ AND label CONTAINS %@", id, name)).firstMatch
    }

    func testLookingAroundAndBack() {
        launch(at: nil)
        reveal("home.tile.pcfiles").tap()
        expect("pcfiles.folder")
        picture("pcfiles-shared")
        line("pcfiles.folder", "Documents").tap()
        XCTAssertTrue(line("pcfiles.file", "Page 2").waitForExistence(timeout: 15))
        picture("pcfiles-documents")
        line("pcfiles.folder", "Taxes").tap()
        expectText("This folder is empty.")
        picture("pcfiles-empty")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(line("pcfiles.file", "Page 2").waitForExistence(timeout: 15))
    }

    func testOpeningAFile() {
        launch(at: "pcfiles-documents")
        let list = line("pcfiles.file", "Shopping list")
        XCTAssertTrue(list.waitForExistence(timeout: 15))
        list.tap()
        XCTAssertTrue(app.navigationBars.matching(NSPredicate(format: "identifier CONTAINS 'Shopping list'")).firstMatch.waitForExistence(timeout: 20))
        picture("pcfiles-opened")
    }

    func testAFileOnItsWayAndCancel() {
        launch(at: "pcfiles-documents")
        let film = line("pcfiles.file", "Holiday")
        XCTAssertTrue(film.waitForExistence(timeout: 15))
        film.tap()
        let cancel = app.buttons["Cancel"].firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 10))
        picture("pcfiles-opening")
        cancel.tap()
        XCTAssertTrue(cancel.waitForNonExistence(timeout: 5))
    }

    func testDownloading() {
        launch(at: "pcfiles-documents")
        expect("pcfiles.download")
        app.buttons.matching(identifier: "pcfiles.download").element(boundBy: 0).tap()
        expectText("It goes to Received.")
        picture("pcfiles-downloading")
    }

    func testAPCThatSharesNothing() {
        launch("connected", ["folders-off"], at: "pcfiles")
        expect("pcfiles.retry")
        expectText("Your PC in your pocket")
        picture("pcfiles-off")
        launch("connected", ["folders-off"], at: "pcfiles", look: "graphite-dark", textSize: "AccessibilityXXXL")
        expect("pcfiles.trouble")
        picture("pcfiles-off-largest")
    }

    func testDarkAndLarge() {
        launch(at: "pcfiles-documents", look: "graphite-dark")
        expect("pcfiles.file")
        picture("pcfiles-graphite-dark")
        launch(at: "pcfiles-documents", textSize: "AccessibilityXXXL")
        expect("pcfiles.file")
        picture("pcfiles-largest")
    }
}
