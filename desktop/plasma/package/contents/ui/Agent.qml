// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import org.kde.plasma.plasma5support as Plasma5Support
import "../code/widget.js" as Widget

// nectarlink-agent, the only way this widget talks to NectarLink (docs/api.md,
// "Widgets"). It keeps the token to itself; nothing here reads a file.
//
// Plasma 6 has one way to run a command from QML: Plasma5Support's `executable`
// source. It's meant for widgets that come from Plasma 5, so it's used in this
// file only. It hands over what a command printed once the command has ended,
// so `--follow` can't work here: `--since` waits for a change and ends, and is
// run again.
Item {
    id: root

    // Whether to keep up with NectarLink.
    property bool active: true
    // Whether someone is looking: then it doesn't slow down.
    property bool eager: false
    // Whether to ask for the phones' notifications too.
    property bool notifications: false
    // The last good answer, or null.
    property var status: null
    // Why there's none: an `error` of docs/api.md, "not_installed", "too_old"
    // or "failed". Empty while there's one, and before the first answer.
    property string error: ""

    property int runs: 0
    property int failures: 0
    property string watching: ""
    // By command: the source that runs it.
    property var sources: ({})

    // Runs nectarlink-agent with `words`; `done` gets its answer. Returns the
    // command, or "" when it would be too long.
    function run(words, done) {
        const script = Qt.resolvedUrl("../code/agent.sh")
        runs += 1
        // Two widgets share Plasma's list of commands.
        const mark = runs + "-" + Math.random().toString(36).slice(2)
        const source = Widget.command(["sh", Widget.pathOf(script), mark].concat(words))
        if (source.length > Widget.LONGEST)
            return ""
        sources[source] = commands.createObject(root, { done: done })
        sources[source].connectSource(source)
        return source
    }

    // The command ended, or its answer isn't wanted any more.
    function forget(source) {
        const old = sources[source]
        if (!old)
            return
        delete sources[source]
        old.disconnectSource(source)
        old.destroy()
    }

    // Asks again now, not when the current pause is over.
    function refresh() {
        failures = 0
        if (active && pause.running) {
            pause.stop()
            watch()
        }
    }

    function watch() {
        pause.stop()
        if (!active || watching !== "")
            return
        const words = ["widget"]
        if (status)
            words.push("--since", String(status.revision))
        // Only once it's known that this one can: an older one takes it for a mistake.
        if (notifications && Widget.hasNotifications(status))
            words.push("--notifications")
        watching = run(words, reply => {
            watching = ""
            overdue.stop()
            if (reply.ok === true && Array.isArray(reply.devices)) {
                failures = 0
                status = reply
                error = ""
                // Not at once: a song that changes is several changes.
                pause.interval = 250
            } else {
                failures += 1
                status = null
                error = String(reply.error || "failed")
                // 5 seconds at first, 30 when NectarLink stays closed.
                pause.interval = (eager ? 5 : Math.min(30, 5 * failures)) * 1000
            }
            if (active)
                pause.restart()
        })
        overdue.restart()
    }

    function stop() {
        pause.stop()
        overdue.stop()
        if (watching !== "") {
            forget(watching)
            watching = ""
        }
    }

    onActiveChanged: active ? watch() : stop()
    onNotificationsChanged: {
        stop()
        watch()
    }
    Component.onCompleted: watch()
    Component.onDestruction: stop()

    Timer {
        id: pause
        onTriggered: root.watch()
    }

    // The command gives up by itself after 30 seconds. This is for one that
    // went without a word.
    Timer {
        id: overdue
        interval: 60000
        onTriggered: {
            root.stop()
            root.watch()
        }
    }

    // One for each command: a DataSource keeps the name of every command it
    // was ever given, and each new one takes it longer.
    Component {
        id: commands
        Plasma5Support.DataSource {
            property var done
            engine: "executable"
            onNewData: (source, data) => {
                if (data["exit code"] === undefined || !root.sources[source])
                    return
                root.forget(source)
                done(Widget.answer(data["stdout"], data["exit code"]))
            }
        }
    }

    // Plasma unloads the engine with its last source.
    Plasma5Support.DataSource {
        engine: "executable"
    }
}
