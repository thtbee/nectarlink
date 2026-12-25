// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PaletteResults in QML tests. Tests set the results
// with setResults(), each as the palette's JSON had it:
// { id, title, subtitle, category, icon, badge, shortcut }.
ListModel {
    property string lastSearch: ""

    function search(query) { lastSearch = query }

    function idAt(row) {
        return row >= 0 && row < count ? String(get(row).itemId || "") : ""
    }

    function setResults(results) {
        clear()
        for (const r of results) {
            append({
                itemId: String(r.id || ""),
                title: String(r.title || ""),
                subtitle: String(r.subtitle || ""),
                category: String(r.category || ""),
                icon: String(r.icon || ""),
                badge: String(r.badge || ""),
                shortcut: String(r.shortcut || "")
            })
        }
    }
}
