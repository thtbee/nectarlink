// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// The Photo backup page in the states a PC can put it in, with a made-up core.
@MainActor
final class BackupScreenTests: XCTestCase {
    override func setUp() async throws {
        continueAfterFailure = false
    }

    private func open(_ state: String? = nil, _ more: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", "connected", "-nl-ui-open", "backup"] + (state.map { ["-nl-ui-state", $0] } ?? []) + more
        app.launch()
        return app
    }

    private func picture(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "shell-backup-\(name)"
        picture.lifetime = .keepAlways
        add(picture)
    }

    func testATapBacksUpAndCanBeStopped() {
        let app = open("backup-done")
        let button = app.buttons["backup.now"]
        XCTAssertTrue(button.waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts["Up to date"].exists)
        picture(app, "done")
        button.tap()
        XCTAssertTrue(app.staticTexts["12 left to copy"].firstMatch.waitForExistence(timeout: 10))
        picture(app, "running")
        app.buttons["Stop the backup"].firstMatch.tap()
        XCTAssertTrue(button.waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Stopped. Your PC goes on with the rest next time."].exists)
    }

    func testABackupThatIsOffSaysWhereToTurnItOn() {
        let app = open("backup-off")
        XCTAssertTrue(app.staticTexts["Off. Turn on Photo backup on the PC, in Settings under Photos."].waitForExistence(timeout: 20))
        XCTAssertFalse(app.buttons["backup.now"].isEnabled)
        picture(app, "off")
    }

    func testAFullDriveIsSaid() {
        let app = open("backup-full", ["-nl-ui-look", "bloom-dark"])
        XCTAssertTrue(app.staticTexts["The drive with the backup folder is full."].waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts["Only the photos you chose"].exists)
        picture(app, "full-dark")
    }

    func testWithoutPhotosItAsksToShareThem() {
        let app = open()
        XCTAssertTrue(app.buttons["Share photos with my PC"].waitForExistence(timeout: 20))
        picture(app, "not-shared")
    }

    func testReadsWellAtTheLargestText() throws {
        let app = open("backup-full", ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
        XCTAssertTrue(app.staticTexts["The drive with the backup folder is full."].waitForExistence(timeout: 20))
        picture(app, "largest-text")
        try app.performAccessibilityAudit(for: [.dynamicType, .sufficientElementDescription, .hitRegion, .trait])
    }
}
