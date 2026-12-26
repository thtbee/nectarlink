// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// The first run from the welcome to a paired PC, with a made-up core, and every state the
/// pairing screen can be in.
@MainActor
final class FirstRunTests: XCTestCase {
    override func setUp() async throws {
        continueAfterFailure = false
    }

    private func open(_ state: String, _ more: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-nl-ui-test", state] + more
        app.launch()
        return app
    }

    private func picture(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "shell-\(name)"
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func tap(_ app: XCUIApplication, _ button: String, file: StaticString = #filePath, line: UInt = #line) {
        let button = app.buttons[button].firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 10), "\(button) isn't there", file: file, line: line)
        button.tap()
    }

    func testFromTheWelcomeToAPairedPC() {
        let app = open("first-run")
        XCTAssertTrue(app.buttons["welcome.continue"].waitForExistence(timeout: 20))
        picture(app, "welcome-1")
        tap(app, "welcome.continue")
        XCTAssertTrue(app.staticTexts["How it works on iPhone"].waitForExistence(timeout: 5))
        picture(app, "welcome-2")
        tap(app, "welcome.continue")
        XCTAssertTrue(app.buttons["welcome.copy_link"].waitForExistence(timeout: 5))
        picture(app, "welcome-3")
        tap(app, "welcome.pair")

        // Why iOS will ask comes before it asks.
        XCTAssertTrue(app.buttons["pair.continue"].waitForExistence(timeout: 5))
        picture(app, "network-question")
        tap(app, "pair.continue")

        tap(app, "pair.nearby.studio-pc")
        XCTAssertTrue(app.buttons["pair.match"].waitForExistence(timeout: 5))
        picture(app, "compare")
        tap(app, "pair.match")

        XCTAssertTrue(app.staticTexts["Studio PC is paired."].waitForExistence(timeout: 5))
        picture(app, "paired")
        tap(app, "pair.not_now")
        XCTAssertTrue(app.tabBars.buttons["Home"].waitForExistence(timeout: 5))
    }

    func testLookingAroundFirst() {
        let app = open("first-run")
        tap(app, "welcome.skip")
        XCTAssertTrue(app.tabBars.buttons["Settings"].waitForExistence(timeout: 5))
    }

    func testCodesThatDifferPairNothing() {
        let app = open("pair-compare")
        tap(app, "pair.differ")
        XCTAssertTrue(app.staticTexts["The codes didn't match, so nothing was paired."].waitForExistence(timeout: 5))
    }

    func testAPCCanStartIt() {
        let app = open("pair-asked")
        XCTAssertTrue(app.staticTexts["Studio PC wants to pair with this iPhone."].waitForExistence(timeout: 10))
        picture(app, "asked")
        tap(app, "Compare codes")
        XCTAssertTrue(app.buttons["pair.match"].waitForExistence(timeout: 5))
    }

    func testALinkFromOutsideAsksFirst() {
        let app = open("pair-link")
        XCTAssertTrue(app.staticTexts["Pair with Studio PC?"].waitForExistence(timeout: 10))
        picture(app, "link")
        tap(app, "pair.agree")
        XCTAssertTrue(app.buttons["pair.continue"].waitForExistence(timeout: 5))
        tap(app, "pair.continue")
        XCTAssertTrue(app.buttons["pair.match"].waitForExistence(timeout: 10))
    }

    func testEveryErrorSaysWhatToDo() {
        for (state, text, button) in [
            ("pair-no-network", "Your iPhone isn't on Wi-Fi. Connect it to the same network as your PC.", "Try again"),
            ("pair-network-refused", "NectarLink can't see your network. In Settings, turn on Local Network for NectarLink.", "Open Settings"),
            ("pair-no-answer", "No answer from your PC. Its firewall may block NectarLink, or this Wi-Fi keeps devices apart, as guest networks do.", "Try again"),
            ("pair-too-old", "Update NectarLink on your PC, then scan again.", "Scan a code"),
        ] {
            let app = open(state)
            XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 10), state)
            XCTAssertTrue(app.buttons[button].waitForExistence(timeout: 10), "\(state): no “\(button)”")
            picture(app, state)
        }
    }

    func testWhatAPCPutsOverTheScreen() {
        var app = open("ringing")
        XCTAssertTrue(app.buttons["ringing.stop"].waitForExistence(timeout: 10))
        picture(app, "ringing")
        tap(app, "ringing.stop")
        XCTAssertTrue(app.buttons["ringing.stop"].waitForNonExistence(timeout: 5))

        app = open("link-arrived")
        XCTAssertTrue(app.staticTexts["Studio PC sent a link: nectarlink.org"].waitForExistence(timeout: 10))
        picture(app, "link-arrived")
        tap(app, "Dismiss")

        app = open("unlock-asked")
        XCTAssertTrue(app.buttons["unlock.yes"].waitForExistence(timeout: 10))
        picture(app, "unlock")
        tap(app, "unlock.no")
        XCTAssertTrue(app.buttons["unlock.yes"].waitForNonExistence(timeout: 5))
    }

    func testTheFirstRunIsAccessibleAtTheLargestText() throws {
        // Every page in one go, with a name for each thing that's wrong.
        continueAfterFailure = true
        for state in ["first-run", "pair", "pair-compare", "paired", "pair-no-answer"] {
            let app = open(state, ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"])
            XCTAssertTrue(app.buttons.firstMatch.waitForExistence(timeout: 10))
            picture(app, "largest-\(state)")
            try app.performAccessibilityAudit(for: [.dynamicType, .textClipped, .hitRegion, .sufficientElementDescription]) { issue in
                print("NL-AUDIT \(state): \(issue.compactDescription) | \(issue.element?.debugDescription.prefix(300) ?? "no element")")
                return false
            }
        }
    }
}
