// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust FolderSync in QML tests. `clash` is what `problem`
// answers when two folders get the same place on the PC and one goes both ways.
QtObject {
    property string notes: "{}"
    property string phones: '[{ "id": "phone-1", "name": "Pixel" }]'
    property string clash: "These folders would mix."
    // Each call to setPhone, as [rule, phone].
    property var movedRules: []

    function reset() {
        notes = "{}"
        phones = '[{ "id": "phone-1", "name": "Pixel" }]'
        movedRules = []
    }
    function foldersFor(phone, rule, folders, base, keepNames) {
        return JSON.stringify(JSON.parse(folders).map(f => base.length === 0 ? "C:/Suggested/" + f.split("/").pop()
            : keepNames ? base + "/" + f.split("/").pop() : base))
    }
    function problem(phone, rule, folders, pcFolders, mode) {
        const places = JSON.parse(pcFolders)
        return mode !== "one_way_phone_to_pc" && new Set(places).size < places.length ? clash : ""
    }
    function setPhone(rule, phone) { movedRules = movedRules.concat([[rule, phone]]) }
}
