// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Testing
import UniformTypeIdentifiers
@testable import NectarlinkShared

@Suite struct ItemTypesTests {
    @Test func aPhotoGoesAsItsOriginal() {
        #expect(ItemTypes.kind(of: [.heic, .jpeg]) == .file(.heic))
        #expect(ItemTypes.kind(of: [.livePhoto, .heic, .quickTimeMovie]) == .file(.heic))
        #expect(ItemTypes.kind(of: [ItemTypes.liveBundle, .jpeg]) == .file(.jpeg))
        #expect(ItemTypes.kind(of: [.quickTimeMovie]) == .file(.quickTimeMovie))
    }

    @Test func aWebPageIsALinkAndATextFileIsAFile() {
        #expect(ItemTypes.kind(of: [.url]) == .link)
        #expect(ItemTypes.kind(of: [.url, .plainText]) == .link)
        #expect(ItemTypes.kind(of: [.plainText]) == .text)
        #expect(ItemTypes.kind(of: [.utf8PlainText, .fileURL]) == .file(.utf8PlainText))
        #expect(ItemTypes.kind(of: [.pdf, .fileURL]) == .file(.pdf))
        #expect(ItemTypes.kind(of: [.folder, .fileURL]) == .folder)
    }

    @Test func aPictureFromAWebPageIsThePicture() {
        #expect(ItemTypes.kind(of: [.png, .url]) == .file(.png))
    }

    @Test func nothingToSendIsNothing() {
        #expect(ItemTypes.kind(of: []) == nil)
        #expect(ItemTypes.kind(of: [.livePhoto]) == nil)
    }

    @Test func liveAndVideoAreToldApart() {
        #expect(ItemTypes.isLive([.livePhoto, .heic]))
        #expect(!ItemTypes.isVideo([.livePhoto, .heic, .quickTimeMovie]))
        #expect(ItemTypes.isVideo([.quickTimeMovie]))
    }

    @Test func aNameKeepsOneEnding() {
        let file = URL(filePath: "/tmp/x/IMG.HEIC")
        #expect(ItemTypes.name("IMG_0001", type: .heic, file: file) == "IMG_0001.HEIC")
        #expect(ItemTypes.name("IMG_0001.heic", type: .heic, file: file) == "IMG_0001.heic")
        #expect(ItemTypes.name("Report 1.2", type: .pdf, file: URL(filePath: "/tmp/a.pdf")) == "Report 1.2.pdf")
        #expect(ItemTypes.name(nil, type: .heic, file: file) == "IMG.HEIC")
        #expect(ItemTypes.name("Picture", type: .png, file: URL(filePath: "/tmp/a")) == "Picture.png")
    }
}
