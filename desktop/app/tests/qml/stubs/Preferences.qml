// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Preferences in QML tests: Bloom, light.
QtObject {
    property string theme: "bloom"
    property string uiLanguage: "en"
    property string colorMode: "light"
    property bool amoled: false
    property bool enterSends: false
    property bool markReadOnPhone: false
    property bool showChatAppsInMessages: true
    property bool starPromptDone: false
    property bool starPromptUpdated: false
    property int starPromptMinutes: 0
    property bool communityPromptDone: false
    property bool communityPromptDue: false
    property int communityPromptCount: 0
    property bool quietWhenLocked: false
    property int uiScale: 100
    property int textSize: 100
    property string fontFamily: ""
    property string textRendering: "auto"
    property bool defaultNativeText: false
    property string systemFont: "Stub System Font"
    property var stubFontFamilies: []
    function fontFamilies() { return JSON.stringify(stubFontFamilies) }
    property bool combMotion: false
    property string fluentBackdrop: "mica"
    property string seed: ""
    property string commandPaletteHotkey: ""
    property bool streamPcAudioToPhone: false
    property string mediaTime: "remaining"
    property bool exclusivePlayback: false
    property string mediaView: "player"
    property bool mediaSolidColour: false
    property string mediaPlayerOrder: "auto"
    property string mediaPlayerCustomOrder: "[]"
    property bool nectarIsland: true
    property bool nectarIslandCalls: true
    property bool nectarIslandMedia: true
    property string nectarIslandEdge: "top"
    property string nectarIslandPosition: "center"
    property bool nectarIslandStepAside: true
    property string nectarIslandLook: "dark"
    property bool nectarIslandPcMedia: false
    property bool nectarIslandNotifications: true
    property bool nectarIslandTransfers: true
    property int nectarIslandSize: 100
    property bool menuBarStatus: true
    property string trayLeftClick: "open"
    property string trayDoubleClick: "open"
    property string trayMiddleClick: "none"
    property string trayMiddleDoubleClick: "none"
    property string trayWheel: "none"
    property string trayHover: "off"
    property bool mediaTray: false
    property bool mediaTrayKeep: false
    property string newSettings: "[]"
    property var seenSections: []
    function markNewSettingsSeen(section) { seenSections = seenSections.concat([section]) }
    // Apps pinned to the top of the Apps page (#477), by device.
    property int pinsRevision: 0
    property var pins: ({})
    function pinnedApps(device) { return JSON.stringify(pins[device] || []) }
    function setAppPinned(device, key, on) {
        const next = Object.assign({}, pins)
        const list = (next[device] || []).filter(k => k !== key)
        next[device] = on ? list.concat([key]) : list
        pins = next
        pinsRevision++
    }
    property string settingsLayout: "sidebar"
    property bool settingsLayoutOffer: false
    property var layoutAnswers: []
    function answerSettingsLayoutOffer(tryIt) {
        layoutAnswers = layoutAnswers.concat([tryIt])
        settingsLayoutOffer = false
        if (tryIt)
            settingsLayout = "one_page"
    }
    property bool hideFromScreenCapture: false
    property bool hideFromScreenCaptureSupported: false
    property bool clearPhotoThumbnailsOnDisconnect: false
    property bool rightClickLongPress: false
    property bool hideMirrorToolbar: false
    property bool mirrorToolbarBottom: false
    property bool mirrorToolbarLeft: false
    property bool mirrorToolbarOutside: false
    property string mirrorToolbarLayout: "top"
    property bool closeToTray: true
    property bool closeChoiceMade: false
    property bool screenEdgeDrop: false
    property string screenEdgeDropSide: "right"
    // Devices pinned to the sidebar (#873), as the app keeps them: a JSON
    // list of IDs, changed only through the calls below.
    property string railDevices: "[]"
    function maxRailDevices() { return 8 }
    function railList() {
        try { return JSON.parse(railDevices) } catch (e) { return [] }
    }
    function setRailPinned(deviceId, on) {
        const list = railList()
        if (on === (list.indexOf(deviceId) >= 0))
            return
        if (!on)
            railDevices = JSON.stringify(list.filter(id => id !== deviceId))
        else if (list.length < maxRailDevices())
            railDevices = JSON.stringify(list.concat([deviceId]))
    }
    function moveRailDevice(deviceId, to) {
        const list = railList()
        const from = list.indexOf(deviceId)
        if (from < 0)
            return
        list.splice(from, 1)
        list.splice(Math.max(0, Math.min(to, list.length)), 0, deviceId)
        railDevices = JSON.stringify(list)
    }
}
