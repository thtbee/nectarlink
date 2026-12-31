// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.kirigami as Kirigami
import org.kde.kquickcontrolsaddons as KQuickControlsAddons
import "../code/widget.js" as Widget

// NectarLink in a panel or on the desktop.
PlasmoidItem {
    id: root

    readonly property var devices: agent.status ? agent.status.devices : []
    readonly property var media: agent.status ? agent.status.media : null
    readonly property var shown: Widget.shownDevice(devices, Plasmoid.configuration.device)

    // The phones' notifications: null while NectarLink's settings keep them back,
    // undefined while they aren't asked for or NectarLink is too old to have them.
    readonly property var notifications: Plasmoid.configuration.showNotifications && agent.status
        ? agent.status.notifications : undefined
    // Why there are none, in words, or "".
    readonly property string notificationsNote: !Plasmoid.configuration.showNotifications || !agent.status ? ""
        : !Widget.hasNotifications(agent.status) ? i18n("Notifications need NectarLink 0.1.9 or newer.")
        : notifications === null ? i18n("To see notifications here, turn on Notifications and messages in NectarLink's Settings, under Connection.")
        : ""

    // What stands in for the devices when there are none to show.
    readonly property var problem: describeProblem(agent.error, agent.status)
    // What came of something, by device ID, for a moment.
    property var notes: ({})
    // The device files dragged over the panel would go to.
    property string dropTarget: ""
    // Whether files are dragged over the icon or the popup, or were a moment
    // ago: on the way from one to the other, Plasma would close the popup.
    property bool dragging: false
    property bool openedByDrag: false
    hideOnWindowDeactivate: !dragging

    switchWidth: Kirigami.Units.gridUnit * 14
    // On the desktop it can be as low as what it shows (FullView's `least`).
    switchHeight: Kirigami.Units.gridUnit * (Plasmoid.formFactor === PlasmaCore.Types.Planar ? 4 : 8)

    Plasmoid.icon: "nectarlink"
    toolTipMainText: shown ? Widget.oneLine(shown.name) : Plasmoid.title
    toolTipSubText: shown ? describe(shown) : problem.title
    toolTipTextFormat: Text.PlainText

    compactRepresentation: CompactView { widget: root }
    fullRepresentation: FullView { widget: root }

    onExpandedChanged: {
        if (root.expanded)
            agent.refresh()
        else
            openedByDrag = false
    }

    Plasmoid.contextualActions: [
        PlasmaCore.Action {
            text: i18nc("@action:inmenu", "Open NectarLink")
            icon.name: "nectarlink-symbolic"
            visible: agent.error !== "not_installed"
            onTriggered: root.openApp()
        }
    ]

    function percent(level) {
        return i18nc("battery charge", "%1%", level)
    }

    function connection(device) {
        if (device.link === "connecting")
            return i18n("Connecting…")
        if (!device.online) {
            if (!device.lastSeen)
                return i18n("Not connected")
            const seen = new Date(device.lastSeen * 1000)
            const today = Widget.sameDay(seen, new Date())
            return i18nc("%1 is a time, or a date and time", "Last seen %1",
                today ? seen.toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : seen.toLocaleString(Qt.locale(), Locale.ShortFormat))
        }
        const names = {
            lan: i18n("Connected over Wi-Fi"),
            usb: i18n("Connected over USB"),
            usbnet: i18n("Connected over USB"),
            bluetooth: i18n("Connected over Bluetooth"),
            relay: i18n("Connected over the internet"),
        }
        // Turned off, only what's out of the ordinary is left: charging, or away.
        const link = Plasmoid.configuration.showConnection ? names[device.link] || i18n("Connected") : ""
        if (!Widget.charging(device))
            return link
        const minutes = device.battery.fullInMinutes
        const charge = !minutes ? i18n("charging")
            : minutes < 60 ? i18np("full in %1 minute", "full in %1 minutes", minutes)
            : i18nc("%1 hours, %2 minutes", "full in %1 h %2 min", Math.floor(minutes / 60), minutes % 60)
        return link === "" ? charge.charAt(0).toUpperCase() + charge.slice(1)
            : i18nc("%1 is the connection, %2 the charging", "%1, %2", link, charge)
    }

    function describe(device) {
        const level = Widget.level(device), link = connection(device)
        if (level < 0 || link === "")
            return level < 0 ? link : percent(level)
        return i18nc("%1 is the charge, %2 the connection", "%1 · %2", percent(level), link)
    }

    function describeProblem(error, status) {
        const nothing = { icon: "", title: "", text: "", action: null }
        if (status) {
            if (status.devices.length > 0)
                return nothing
            if (!status.devicesReady)
                return { icon: "nectarlink", title: i18n("NectarLink is starting"), text: "", action: null }
            return {
                icon: "smartphone-symbolic", title: i18n("No device paired"),
                text: i18n("Pair your phone in NectarLink, and it shows here."), action: openAction,
            }
        }
        switch (error) {
        case "":
            return nothing
        case "not_installed":
            return {
                icon: "smartphone-symbolic", title: i18n("NectarLink isn't installed"),
                text: i18n("This widget shows what the NectarLink app knows about your phone. If you have it as an AppImage, open it once."),
                action: websiteAction,
            }
        case "app_closed":
            return { icon: "nectarlink", title: i18n("NectarLink is closed"), text: "", action: openAction }
        case "api_off":
            return {
                icon: "nectarlink", title: i18n("Local automation API is off"),
                text: i18n("The widget gets everything through it. Turn it on in NectarLink's Settings, under Connection."), action: openAction,
            }
        case "too_old":
            return {
                icon: "nectarlink", title: i18n("Update NectarLink"),
                text: i18n("This widget needs NectarLink 0.1.8 or newer."), action: openAction,
            }
        }
        return { icon: "nectarlink", title: i18n("NectarLink doesn't answer"), text: i18n("Trying again…"), action: openAction }
    }

    function say(device, text) {
        notes = Object.assign({}, notes, { [device.id]: text })
        forget.restart()
    }

    // Ctrl+V with files on the clipboard: like dropping them on `device`. With
    // none, each device says how it gets them. Returns whether they were sent.
    function paste(event, device) {
        if (!event.matches(StandardKey.Paste) || devices.length === 0)
            return false
        const urls = clipboard.contentFormat("text/uri-list")
        if (!urls || urls.length === 0)
            return false
        event.accepted = true
        // Held down, it's still one paste.
        if (event.isAutoRepeat)
            return false
        if (device) {
            sendFiles(device, urls)
            return true
        }
        for (const each of devices)
            say(each, i18nc("@info under each of several devices", "Point here and paste again to send"))
        return false
    }

    function dragEntered() {
        dragEnd.stop()
        dragging = true
    }

    // Dropped somewhere else, it closes soon; dropped here, once it's said what came of it.
    function dragLeft(dropped) {
        dragEnd.interval = dropped ? 4000 : 1000
        dragEnd.restart()
    }

    function openForDrag() {
        if (!expanded) {
            openedByDrag = true
            expanded = true
        }
    }

    function openApp() {
        agent.run(["start"], () => agent.refresh())
        expanded = false
    }

    function press(action, device) {
        // For the clipboard, NectarLink itself says how it went: it may be
        // marked private and stay here.
        agent.run(["widget", action, "--device", device.id], reply => {
            if (reply.ok !== true)
                say(device, i18n("That didn't work. Look in NectarLink."))
        })
    }

    function dismiss(entry) {
        agent.run(["widget", "dismiss", "--device", entry.deviceId, "--key", entry.key], reply => {
            if (reply.ok !== true && reply.error !== "no_notification")
                say({ id: entry.deviceId }, i18n("That didn't work. Look in NectarLink."))
        })
    }

    // It's written and sent in NectarLink's window.
    function reply(entry) {
        agent.run(["widget", "reply", "--device", entry.deviceId, "--key", entry.key], answer => {
            if (answer.ok === true)
                expanded = false
            else
                say({ id: entry.deviceId }, answer.error === "no_notification" ? i18n("That notification is gone from the phone.")
                    : i18n("That didn't work. Look in NectarLink."))
        })
    }

    function pressMedia(action, media) {
        const on = media.device ? ["--device", media.device] : []
        agent.run(["widget", action, "--player", media.player].concat(on), () => {})
    }

    function chooseFiles(device) {
        files.device = device
        files.open()
    }

    function sendFiles(device, urls) {
        const paths = Array.from(urls, Widget.pathOf)
        if (paths.length === 0 || paths.indexOf("") >= 0) {
            say(device, i18n("Only files on this PC can be sent."))
            return
        }
        const sent = agent.run(["widget", "send", "--device", device.id, "--"].concat(paths), reply => {
            if (reply.ok === true)
                say(device, device.online ? i18np("Sending %1 item", "Sending %1 items", paths.length)
                    : i18np("%1 item goes when it's connected again", "%1 items go when it's connected again", paths.length))
            else if (reply.error === "too_old")
                say(device, i18n("Update NectarLink to send files from here."))
            else if (reply.error === "too_large")
                say(device, i18n("That's too much at once."))
            else if (["waiting_for_user", "not_answered", "timeout"].indexOf(reply.error) >= 0)
                say(device, i18n("NectarLink asks you first. Allow it in its window, then send it again."))
            else if (reply.error === "denied_by_user")
                say(device, i18n("Not sent: you said no in NectarLink."))
            else
                say(device, i18n("NectarLink couldn't send that."))
        })
        if (sent === "")
            say(device, i18n("Too many files at once. Send their folder instead."))
    }

    Agent {
        id: agent
        // Not on another activity's desktop, where nobody sees it.
        active: root.Window.window !== null && root.Window.window.visible
        eager: root.expanded
        notifications: Plasmoid.configuration.showNotifications
    }

    KQuickControlsAddons.Clipboard { id: clipboard }

    Timer {
        id: forget
        interval: 6000
        onTriggered: root.notes = ({})
    }

    Timer {
        id: dragEnd
        onTriggered: {
            root.dragging = false
            if (root.openedByDrag)
                root.expanded = false
        }
    }

    // Here and not in the popup, which closes when this opens.
    FileDialog {
        id: files
        property var device: null
        title: device ? i18nc("@title:window %1 is a device", "Send to %1", Widget.oneLine(device.name)) : ""
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            root.sendFiles(device, selectedFiles)
            root.expanded = true
        }
    }

    Kirigami.Action {
        id: openAction
        text: i18nc("@action:button", "Open NectarLink")
        icon.name: "window-symbolic"
        onTriggered: root.openApp()
    }
    Kirigami.Action {
        id: websiteAction
        text: i18nc("@action:button", "Open nectarlink.org")
        icon.name: "internet-services-symbolic"
        onTriggered: Qt.openUrlExternally("https://nectarlink.org")
    }
}
