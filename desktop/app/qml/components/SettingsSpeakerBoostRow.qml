// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Sound and media: the PC's sound shaped for a phone's small speaker.
// Off, it goes as it is, which is what headphones want.
ListRow {
    iconPath: StrokeIcons.speaker
    title: qsTranslate("SettingsPage", "Boost sound for phone speakers")
    description: qsTranslate("SettingsPage", "Makes this PC's sound fuller and a little louder on a phone's own speaker. Leave it off for headphones.")
    Toggle {
        label: qsTranslate("SettingsPage", "Boost sound for phone speakers")
        checked: Preferences.boostPhoneSpeaker
        onToggled: (on) => Preferences.boostPhoneSpeaker = on
    }
}
