// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Testing
@testable import NectarLink

@MainActor
@Suite("Router")
struct RouterTests {
    @Test func opensOnTheTabThatShows() {
        let router = Router()
        router.open(.timeline)
        router.tab = .settings
        router.open(.about)
        #expect(router.homePath == [.timeline])
        #expect(router.settingsPath == [.about])
    }

    @Test func jumpingPutsTheSheetAwayAndStartsOver() {
        let router = Router()
        router.open(.timeline)
        router.sheet = .pcPicker
        router.jump(to: .home, .received)
        #expect(router.sheet == nil)
        #expect(router.homePath == [.received])
    }

    /// A note isn't told while its chat is what one looks at.
    @Test func knowsWhatIsOnScreen() {
        let router = Router()
        router.jump(to: .home, .chat("a"))
        #expect(router.shows(.chat("a")) && !router.shows(.chat("b")))
        router.sheet = .sendFiles
        #expect(!router.shows(.chat("a")), "under a sheet")
        router.sheet = nil
        router.tab = .remote
        #expect(!router.shows(.chat("a")), "on another tab")
        router.open(.chat("a"))
        #expect(router.shows(.chat("a")))
        router.open(.timeline)
        #expect(!router.shows(.chat("a")), "under another page")
    }

    @Test func onlyTasksAndNotesShowABannerInTheApp() {
        #expect(Notifier.showsInApp(Notifier.chatPrefix + "1") && Notifier.showsInApp(DeskReminders.prefix + "1"))
        #expect(!Notifier.showsInApp("doorbell:waiting:pc") && !Notifier.showsInApp("link"))
    }

    @Test func leavesTheScreensOfAPCThatIsGone() {
        let router = Router()
        router.homePath = [.timeline, .chat("a"), .received]
        router.settingsPath = [.pc("b")]
        router.leave(pc: "a")
        #expect(router.homePath == [.timeline])
        #expect(router.settingsPath == [.pc("b")])
    }
}

@Suite("PairingLink")
struct PairingLinkTests {
    @Test func readsTheNameAndThePC() {
        let link = PairingLink(" nectarlink://pair?v=0&id=abc&s=secret&n=Studio%20PC\n")
        #expect(link?.peer == "abc")
        #expect(link?.name == "Studio PC")
        #expect(link?.text == "nectarlink://pair?v=0&id=abc&s=secret&n=Studio%20PC")
    }

    @Test(arguments: [
        "", "https://nectarlink.org/pair?id=abc", "nectarlink://open?id=abc", "nectarlink://pair?v=0", "nectarlink://pair?id=",
        "WIFI:S:Home;T:WPA;P:secret;;",
    ])
    func refusesAnythingElse(_ text: String) {
        #expect(PairingLink(text) == nil)
    }

    /// As a PC really writes it: "Bee's PC + 1".
    @Test func aPlusIsASpaceAndAWrittenPlusStays() {
        #expect(PairingLink("nectarlink://pair?v=0&id=a&s=b&n=Bee%27s+PC+%2B+1&a=192.168.1.5%3A54412")?.name == "Bee's PC + 1")
    }

    @Test func aNameCannotCarryLineBreaksOrGoOnForever() {
        #expect(PairingLink("nectarlink://pair?id=a&n=One%0ATwo")?.name == "OneTwo")
        #expect(PairingLink("nectarlink://pair?id=a&n=" + String(repeating: "x", count: 500))?.name?.count == 64)
        #expect(PairingLink("nectarlink://pair?id=a&n=%20")?.name == nil)
    }
}
