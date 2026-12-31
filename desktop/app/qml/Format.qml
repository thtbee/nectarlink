// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick
import app.nectarlink

// How the app writes days, sizes, keys and links, in one place, so no two
// pages differ.
QtObject {
    id: format

    // The locale's long date without its year: whole, with the word a
    // language joins it with (es "3 de marzo de 2026", ru "3 марта 2026 г.",
    // ko "2026년 3월 3일").
    function withoutYear(pattern) {
        return pattern.replace(/^y+\s*['\u2019]?[\u5e74\ub144]?['\u2019]?\s*|(?:[\s,\u202f]+'[^']*')?[\s,\u202f]+y+(?:[\s\u202f]*'[^']*'\.?)?(?=\s|$)/g, "")
    }

    // How many days before `now` a time is, by the calendar: 0 today, 1 yesterday.
    function daysAgo(ms, now) {
        const then = new Date(ms)
        const today = now === undefined ? new Date() : new Date(now)
        // By the date alone in UTC, so a day the clocks changed counts as one.
        return Math.round((Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())
                           - Date.UTC(then.getFullYear(), then.getMonth(), then.getDate())) / 86400000)
    }

    // "Today", "Yesterday", or the long date, with the year only when it
    // isn't this one: for the separators between days.
    function day(ms) {
        return _day(ms, (pattern) => pattern)
    }
    // The same with a short month and no weekday: "3 Mar".
    function shortDay(ms) {
        return _day(ms, (pattern) => pattern.replace(/dddd[,\s]*|[,\s]*dddd/g, "").replace(/MMMM/g, "MMM"))
    }
    function _day(ms, shorten) {
        if (!ms || ms <= 0)
            return ""
        const ago = daysAgo(ms)
        if (ago === 0)
            return qsTranslate("MessagesPage", "Today")
        if (ago === 1)
            return qsTranslate("MessagesPage", "Yesterday")
        const date = new Date(ms)
        const locale = Qt.locale()
        let pattern = shorten(locale.dateFormat(Locale.LongFormat))
        if (date.getFullYear() === new Date().getFullYear())
            pattern = withoutYear(pattern)
        return date.toLocaleDateString(locale, pattern)
    }

    // "14:05", "Yesterday", "Tue", or a date: when something happened, in a list.
    function shortTime(ms) {
        const date = new Date(ms)
        const locale = Qt.locale()
        const ago = daysAgo(ms)
        if (ago === 0)
            return date.toLocaleTimeString(locale, Locale.ShortFormat)
        if (ago === 1)
            return qsTranslate("MessagesPage", "Yesterday")
        return ago > 1 && ago < 7 ? date.toLocaleDateString(locale, "ddd") : date.toLocaleDateString(locale, Locale.ShortFormat)
    }

    // "820 B", "12 KB", "3.4 MB": in the language's own number format.
    function bytes(count) {
        const n = Math.max(0, Number(count) || 0)
        if (n < 1024)
            return qsTranslate("TransferItem", "%1 B").arg(Math.round(n))
        const units = [qsTranslate("TransferItem", "%1 KB"), qsTranslate("TransferItem", "%1 MB"),
                       qsTranslate("TransferItem", "%1 GB"), qsTranslate("TransferItem", "%1 TB")]
        let value = n / 1024
        let unit = 0
        while (value >= 1024 && unit < units.length - 1) {
            value /= 1024
            unit++
        }
        return units[unit].arg(unit > 0 && value < 10 ? Qt.locale().toString(value, "f", 1) : Math.round(value))
    }

    // A shortcut as this system writes it: "Ctrl+Shift+Z", or "⇧⌘Z" on a
    // Mac, where Qt's Ctrl is the Command key.
    function keys(shortcut) {
        return Qt.platform.os === "osx" ? macKeys(shortcut) : shortcut
    }
    function macKeys(shortcut) {
        const parts = shortcut.split("+")
        const key = parts.pop()
        const has = (names) => parts.some((part) => names.indexOf(part) >= 0)
        // Also as German, Spanish and French keyboards and texts name them.
        // The Control key is what's written "Win" (comboOf).
        return (has(["Win"]) ? "\u2303" : "") + (has(["Alt"]) ? "\u2325" : "") + (has(["Shift", "Umschalt", "May\u00fas", "Maj"]) ? "\u21e7" : "")
            + (has(["Ctrl", "Strg"]) ? "\u2318" : "") + key
    }

    // A text with shortcuts in it, such as "Undo (Ctrl+Z)", as this system
    // writes them.
    function withKeys(text) {
        return Qt.platform.os === "osx" ? withMacKeys(text) : text
    }
    function withMacKeys(text) {
        return text.replace(/\b(?:(?:Ctrl|Strg|Alt|Shift|Umschalt|May\u00fas|Maj)\+)+[A-Za-z0-9\u00c0-\u024f]+/g, (keys) => macKeys(keys))
    }

    // The keys of `event` as a shortcut, or "" for none (a modifier alone, a
    // key without one, or a key shortcuts can't use).
    function comboOf(event) {
        const mods = []
        if (event.modifiers & Qt.ControlModifier) mods.push("Ctrl")
        if (event.modifiers & Qt.AltModifier) mods.push("Alt")
        if (event.modifiers & Qt.ShiftModifier) mods.push("Shift")
        if (event.modifiers & Qt.MetaModifier) mods.push(Qt.platform.os === "linux" ? "Super" : "Win")
        const key = shortcutKey(event.key) || keyByPlace(event.key, event.nativeScanCode)
        return mods.length === 0 || key.length === 0 ? "" : mods.concat([key]).join("+")
    }
    function shortcutKey(key) {
        if (key === Qt.Key_Space)
            return "Space"
        if ((key >= Qt.Key_A && key <= Qt.Key_Z) || (key >= Qt.Key_0 && key <= Qt.Key_9))
            return String.fromCharCode(key)
        if (key >= Qt.Key_F1 && key <= Qt.Key_F12)
            return "F" + (key - Qt.Key_F1 + 1)
        return punctuationKey(key)
    }
    // The key of a keyboard that writes Greek, Cyrillic, Arabic or the like, by its place on a US
    // one, as the system's own shortcuts go: "B" for the key of \u0438. "" for any other: a Latin
    // letter with an accent is one AltGr types. Windows and Linux number the places alike.
    function keyByPlace(key, scanCode) {
        if (Qt.platform.os === "osx" || !scanCode || key < 0x370 || key >= 0x1d00)
            return ""
        const place = Qt.platform.os === "linux" ? scanCode - 8 : scanCode
        const rows = [[0x02, "1234567890-="], [0x10, "QWERTYUIOP[]"], [0x1e, "ASDFGHJKL;'`"], [0x2b, "\\ZXCVBNM,./"]]
        const row = rows.find((r) => place >= r[0] && place < r[0] + r[1].length)
        return row ? row[1][place - row[0]] : ""
    }
    // A punctuation key by what it types on a US keyboard without Shift, as
    // the PC's shortcut parser reads it (hotkey_keys.rs): Ctrl+` (#1281), and
    // Ctrl+Shift+` rather than Ctrl+Shift+~. "" for any other key.
    function punctuationKey(key) {
        switch (key) {
        case Qt.Key_QuoteLeft: case Qt.Key_AsciiTilde: return "`"
        case Qt.Key_Minus: case Qt.Key_Underscore: return "-"
        case Qt.Key_Equal: case Qt.Key_Plus: return "="
        case Qt.Key_BracketLeft: case Qt.Key_BraceLeft: return "["
        case Qt.Key_BracketRight: case Qt.Key_BraceRight: return "]"
        case Qt.Key_Backslash: case Qt.Key_Bar: return "\\"
        case Qt.Key_Semicolon: case Qt.Key_Colon: return ";"
        case Qt.Key_Apostrophe: case Qt.Key_QuoteDbl: return "'"
        case Qt.Key_Comma: case Qt.Key_Less: return ","
        case Qt.Key_Period: case Qt.Key_Greater: return "."
        case Qt.Key_Slash: case Qt.Key_Question: return "/"
        default: return ""
        }
    }

    // A written shortcut, for one that was pasted: { text, typing }, `text`
    // as Settings writes it and `typing` when apps need those keys themselves
    // (hotkey_keys::needed_for_typing). null when it isn't one.
    function parseKeys(spec) {
        const names = { ctrl: "Ctrl", control: "Ctrl", alt: "Alt", shift: "Shift", win: "Win", super: "Win", meta: "Win" }
        const held = {}
        let key = ""
        // As a Mac writes them too (macKeys).
        const written = spec.replace(/\u2303/g, "Win+").replace(/\u2325/g, "Alt+").replace(/\u21e7/g, "Shift+").replace(/\u2318/g, "Ctrl+")
        for (const raw of written.split("+")) {
            const part = raw.trim()
            const mod = names[part.toLowerCase()]
            if (mod) {
                held[mod] = true
                continue
            }
            if (key.length > 0)
                return null
            if (/^[a-z0-9`\-=\[\]\\;',.\/]$/i.test(part) || /^f([1-9]|1[0-2])$/i.test(part))
                key = part.toUpperCase()
            else if (/^space(bar)?$/i.test(part))
                key = "Space"
            else
                return null
        }
        const mods = ["Ctrl", "Alt", "Shift", "Win"].filter((m) => held[m])
        if (mods.length === 0 || key.length === 0)
            return null
        const plain = key === "Space" || /^[A-Z0-9]$/.test(key)
        const types = plain || key.length === 1
        const text = mods.map((m) => m === "Win" && Qt.platform.os === "linux" ? "Super" : m).concat([key]).join("+")
        return {
            text: text,
            typing: mods.length === 1 && ((mods[0] === "Ctrl" && plain) || (mods[0] === "Shift" && types))
        }
    }

    // A number that stands by itself in the language's own digits: Persian's, which Qt
    // gives only to a translation that asks (`%L1`). Not for a code to compare or type.
    function digits(text) {
        return /^fa/.test(Preferences.uiLanguage)
            ? String(text).replace(/[0-9]/g, (digit) => String.fromCharCode(0x06F0 + Number(digit))) : String(text)
    }

    // "1:05" or "1:02:05": how long a call, a song or a video is, from its seconds.
    function clock(seconds) {
        const all = Math.max(0, Math.floor(seconds))
        const two = (n) => String(n).padStart(2, "0")
        const h = Math.floor(all / 3600)
        const m = Math.floor((all % 3600) / 60)
        return digits((h > 0 ? h + ":" + two(m) : m) + ":" + two(all % 60))
    }

    // A device's, file's or folder's name for a sentence. Written from right to left, a name
    // in Latin letters takes the digits and marks beside it along, and lands in the wrong
    // place; set apart, it stays where the sentence has it (i18n::name does the same).
    function name(text) {
        return text.length > 0 && /^(ar|fa)/.test(Preferences.uiLanguage) ? "\u2068" + text + "\u2069" : text
    }

    // "42%", with the sign where the language puts it.
    function percent(value) {
        return qsTr("%1%").arg(value)
    }

    // Text as HTML with its web links clickable. Quotes are escaped and end a
    // link, so a text can't add attributes to the link it makes. Each link is
    // matched once and trimmed after, so a long one takes no longer than its length.
    function linkified(text) {
        const escaped = text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
            .replace(/"/g, "&quot;").replace(/'/g, "&#39;").replace(/\n/g, "<br>")
        return escaped.replace(/\bhttps?:\/\/[^\s<]+/g, (run) => {
            const quote = run.search(/&quot;|&#39;/)
            let end = quote >= 0 ? quote : run.length
            while (end > 0 && ".,;:!?)]".indexOf(run[end - 1]) >= 0)
                end--
            const url = run.slice(0, end)
            return /^https?:\/\/./.test(url) ? "<a href=\"" + url + "\">" + url + "</a>" + run.slice(end) : run
        })
    }

    // How many texts a message takes: 160 characters of the SMS alphabet in
    // one and 153 in each part of a longer one, where the ones it has to
    // escape count twice; 70 and 67 as soon as there's any other.
    readonly property string _gsm: "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà"
    readonly property string _gsmEscaped: "^{}\\[~]|€\f"
    function smsCount(text) {
        let size = 0
        let one = 160
        let each = 153
        for (let i = 0; i < text.length; i++) {
            if (_gsm.indexOf(text[i]) >= 0)
                size += 1
            else if (_gsmEscaped.indexOf(text[i]) >= 0)
                size += 2
            else {
                size = text.length
                one = 70
                each = 67
                break
            }
        }
        return size <= one ? 1 : Math.ceil(size / each)
    }
}
