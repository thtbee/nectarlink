// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// Every state of the file and scan screens, with made-up files, and a picture of each.
@MainActor
final class FilesScreensTests: XCTestCase {
    override func setUp() async throws {
        continueAfterFailure = false
    }

    private func open(_ state: String, _ app: String = "connected", _ more: [String] = []) -> XCUIApplication {
        let phone = XCUIApplication()
        phone.launchArguments = ["-nl-ui-test", app, "-nl-files", state] + more
        // Not whatever look the test before this one left.
        if !more.contains("-nl-ui-look") { phone.launchArguments += ["-nl-ui-look", "bloom-light"] }
        phone.launch()
        return phone
    }

    private func picture(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "files-\(name)"
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func element(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func see(_ app: XCUIApplication, _ text: String, file: StaticString = #filePath, line: UInt = #line) {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 15), "\"\(text)\" isn't there", file: file, line: line)
    }

    func testReceivedFilesOpenShareAndGo() {
        let app = open("received")
        XCTAssertTrue(element(app, "received.item").waitForExistence(timeout: 20))
        picture(app, "received")

        // Open: Apple's viewer.
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'received.item' AND label CONTAINS 'Shopping list'")).firstMatch.tap()
        let viewer = app.navigationBars.matching(NSPredicate(format: "identifier CONTAINS 'Shopping list'")).firstMatch
        XCTAssertTrue(viewer.waitForExistence(timeout: 15))
        picture(app, "opened")
        // Its first button closes it on iOS 27. On iOS 26 that one lists the files, and
        // closing is on the other side.
        let close = app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].firstMatch
        (close.exists ? close : app.navigationBars.buttons.firstMatch).tap()
        XCTAssertTrue(viewer.waitForNonExistence(timeout: 10), "Apple's viewer is still open")

        // Delete, and the list is one shorter.
        let row = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'received.item' AND label CONTAINS 'Shopping list'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.swipeLeft()
        app.buttons["Delete"].firstMatch.tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 5))
        picture(app, "delete")
        app.alerts.buttons["Delete"].tap()
        XCTAssertTrue(row.waitForNonExistence(timeout: 10))
    }

    /// Through Apple's share sheet and our extension, from one large file, to the app that
    /// sends it. The app doesn't take it before it's opened again: that's how it is when the
    /// app isn't running.
    func testTheShareSheetHandsALargeFileToTheApp() throws {
        let app = open("share-from")
        let row = app.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'received.item' AND label CONTAINS 'Holiday'")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.press(forDuration: 1.2)
        app.buttons["Share"].firstMatch.tap()

        let ours = app.cells.matching(NSPredicate(format: "label == 'NectarLink'")).firstMatch
        XCTAssertTrue(ours.waitForExistence(timeout: 20), "NectarLink isn't in the share sheet")
        picture(app, "share-sheet")
        ours.tap()
        let send = element(app, "share.send")
        XCTAssertTrue(send.waitForExistence(timeout: 20))
        picture(app, "share-choose")
        send.tap()
        let state = element(app, "share.state")
        XCTAssertTrue(state.waitForExistence(timeout: 30))
        see(app, "Ready.")
        picture(app, "share-ready")
        app.buttons["Done"].firstMatch.tap()
        app.terminate()

        let report = FileManager.default.temporaryDirectory.appending(path: "memory-\(UUID().uuidString)")
        let opened = open("outbox", "connected", ["-nl-files-report", report.path])
        see(opened, "Sent to Studio PC")
        see(opened, "Holiday.mov")
        picture(opened, "share-sent")
        let megabytes = try String(contentsOf: report, encoding: .utf8).split(separator: " ").compactMap { Double($0) }.map { $0 / 1_048_576 }
        XCTAssertEqual(megabytes.count, 2)
        let (before, peak) = (try XCTUnwrap(megabytes.first), try XCTUnwrap(megabytes.last))
        print("NL-MEASURED share_extension_before_mb \(Int(before))")
        print("NL-MEASURED share_extension_peak_mb \(Int(peak))")
        // iOS stops it at about 120 MB on an iPhone; the simulator has no such limit.
        XCTAssertLessThan(peak, 80, "it had used \(Int(before)) MB before it copied anything")
    }

    func testNothingReceived() {
        let app = open("received-empty")
        see(app, "Files from your PC show here and in the Files app.")
        picture(app, "received-empty")
    }

    func testKeepReceiving() {
        let app = open("receiving")
        let keep = element(app, "transfer.keep_going")
        XCTAssertTrue(keep.waitForExistence(timeout: 20))
        picture(app, "receiving")
        keep.tap()
        XCTAssertTrue(keep.waitForNonExistence(timeout: 5))
        picture(app, "keep-receiving")
    }

    func testSendingInEveryState() {
        for (state, text) in [
            ("send-gathering", "3 of 4"), ("send-running", "You can leave the app."), ("send-paused", "Keep sending"),
            ("send-waiting", "Waiting for Studio PC."), ("send-done", "Sent to Studio PC"), ("send-failed", "Not enough space on Studio PC."),
        ] {
            let app = open(state)
            see(app, text)
            picture(app, state)
            app.terminate()
        }
    }

    func testSendingToAPCThatIsOff() {
        let app = open("send-waiting", "offline")
        see(app, "It's sent when Studio PC is back")
        picture(app, "send-offline")
    }

    func testAShareForAPCThatIsGoneAsksWhich() {
        let app = open("send-which", "two-pcs")
        see(app, "Send to which PC?")
        picture(app, "send-which")
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Laptop'")).firstMatch.tap()
        element(app, "send.confirm").tap()
        XCTAssertTrue(element(app, "send.confirm").waitForNonExistence(timeout: 5))
    }

    func testAScanIsLookedAtNamedAndSent() {
        let app = open("scan-review")
        XCTAssertTrue(element(app, "scan.send").waitForExistence(timeout: 20))
        picture(app, "scan-review")
        element(app, "scan.send").tap()
        XCTAssertTrue(element(app, "send.progress").waitForExistence(timeout: 10))
        picture(app, "scan-sending")
    }

    func testAScanWithoutACameraSaysSo() {
        let app = open("scan")
        see(app, "This device can't scan.")
        picture(app, "scan-unsupported")
    }

    func testTheLargestTextStillFits() {
        for state in ["received", "send-running", "scan-review"] {
            let app = open(state, "connected", ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
            XCTAssertTrue(app.staticTexts.firstMatch.waitForExistence(timeout: 20))
            picture(app, "largest-\(state)")
            app.terminate()
        }
    }

    private func walk(_ look: String) {
        for state in ["received", "receiving", "send-running", "send-failed", "send-which", "scan-review"] {
            let app = open(state, state == "send-which" ? "two-pcs" : "connected", ["-nl-ui-look", look])
            XCTAssertTrue(app.staticTexts.firstMatch.waitForExistence(timeout: 20))
            picture(app, "\(state)-\(look)")
            app.terminate()
        }
    }

    func testInBloomDark() { walk("bloom-dark") }
    func testInGraphiteDark() { walk("graphite-dark") }

    func testAppleFindsNothingToFixForPeopleWhoCantSeeWell() throws {
        for state in ["received", "receiving", "send-running", "scan-review"] {
            let app = open(state)
            XCTAssertTrue(app.staticTexts.firstMatch.waitForExistence(timeout: 20))
            // Contrast is measured on pictures too, and a page of a scan isn't ours.
            var kinds: XCUIAccessibilityAuditType = [.dynamicType, .hitRegion, .sufficientElementDescription, .trait]
            // It looks for words in the picture. Behind a sheet those of the page below show
            // through, which VoiceOver rightly doesn't read, and a scan is a picture of words.
            if state.hasPrefix("receiv") { kinds.insert(.elementDetection) }
            try app.performAccessibilityAudit(for: kinds) { issue in
                print("NL-AUDIT \(state): \(issue.compactDescription) | \(issue.detailedDescription) | \(String(describing: issue.element))")
                return false
            }
            app.terminate()
        }
    }
}
