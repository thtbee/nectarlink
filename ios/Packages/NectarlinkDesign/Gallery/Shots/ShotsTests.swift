// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import XCTest

/// Opens every page of the gallery in both looks, light and dark, at the largest text size and
/// right to left, keeps a picture of each, and runs Apple's accessibility check on it.
@MainActor
final class ShotsTests: XCTestCase {
    private static let pages = [
        "home", "buttons", "tiles", "rows", "states", "messages", "forms", "type", "colors", "sheet", "tallSheet",
        "empty",
    ]
    private static let looks = ["bloom", "graphite"]
    private static let modes = ["light", "dark"]

    override func setUp() async throws {
        continueAfterFailure = true
    }

    func testEveryPage() throws {
        for look in Self.looks {
            for mode in Self.modes {
                for page in Self.pages { try shoot(page, look, mode, audit: true) }
            }
        }
    }

    func testLargestText() throws {
        for look in Self.looks {
            for page in Self.pages where page != "colors" {
                try shoot(page, look, "light", name: "largest", arguments: [
                    "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL",
                ], audit: true)
            }
        }
    }

    func testRightToLeft() throws {
        for look in Self.looks {
            for page in ["home", "rows", "states", "messages", "forms", "sheet"] {
                try shoot(page, look, "light", name: "arabic", arguments: [
                    "-AppleLanguages", "(ar)", "-AppleLocale", "ar_SA",
                ])
            }
        }
    }

    func testOtherLetters() throws {
        try shoot("home", "graphite", "light", name: "russian", arguments: ["-AppleLanguages", "(ru)", "-AppleLocale", "ru_RU"])
    }

    func testColors() throws {
        for seed in ["black", "sage", "lavender", "ocean"] {
            for mode in Self.modes {
                try shoot("home", "bloom", mode, name: seed, arguments: ["-seed", seed])
                try shoot("rows", "bloom", mode, name: seed, arguments: ["-seed", seed])
            }
        }
    }

    /// Run by itself, with Increase Contrast, Reduce Motion and Reduce Transparency on in the simulator.
    func testAccessibilitySettings() throws {
        for look in Self.looks {
            for mode in Self.modes {
                for page in ["home", "buttons", "tiles", "rows", "states", "forms", "sheet"] {
                    try shoot(page, look, mode, name: "contrast", audit: true)
                }
            }
        }
    }

    private func shoot(
        _ page: String, _ look: String, _ mode: String, name: String? = nil, arguments: [String] = [],
        audit: Bool = false
    ) throws {
        let label = [page, look, mode, name].compactMap(\.self).joined(separator: "-")
        try XCTContext.runActivity(named: label) { _ in
            let app = XCUIApplication()
            app.launchArguments = ["-page", page, "-look", look, "-mode", mode] + arguments
            app.launch()
            let end = app.descendants(matching: .any)["end"].firstMatch
            XCTAssertTrue(end.waitForExistence(timeout: 20), "\(label) didn't open")
            keep("\(label)-1")
            if audit { try check(app, label) }
            var part = 1
            while !end.isHittable, part < 9 {
                app.swipeUp(velocity: .slow)
                part += 1
                keep("\(label)-\(part)")
            }
            app.terminate()
        }
    }

    private func check(_ app: XCUIApplication, _ label: String) throws {
        try app.performAccessibilityAudit { issue in
            if Self.isFine(issue) { return true }
            let element = issue.element.map { "\($0.elementType.rawValue) \"\($0.label)\" \($0.frame)" } ?? "?"
            print("AUDIT \(label): \(issue.compactDescription) | \(element)")
            return false
        }
    }

    /// What Apple's check reports although it's right: each was looked at in the pictures.
    private static func isFine(_ issue: XCUIAccessibilityAuditIssue) -> Bool {
        guard let element = issue.element else {
            // The slider's row hides its words, which the slider says itself.
            return issue.auditType == .elementDetection
        }
        switch issue.auditType {
        case .hitRegion:
            // Only what can be tapped needs 44 points.
            return ![.button, .switch, .slider, .link, .textField, .textView].contains(element.elementType)
        case .contrast:
            // Apple's own bar title, and its switch while it's off. Ours are measured in ThemeTests.
            let isBarTitle = element.elementType == .staticText
                && (element.frame.minY < 130 || element.label == "Send to Studio PC")
            return isBarTitle || element.elementType == .switch
        case .sufficientElementDescription:
            // A file is called what it's called.
            return element.label.hasPrefix("IMG_")
        default:
            return false
        }
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot(), quality: .original)
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
