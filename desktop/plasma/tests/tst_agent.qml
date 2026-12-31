// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import org.kde.plasma.plasma5support as Plasma5Support
import "../package/contents/ui"

// qmltestrunner -import desktop/plasma/tests/stubs -input desktop/plasma/tests
TestCase {
    id: test
    name: "PlasmaWidgetAgent"

    Component {
        id: agents
        Agent {}
    }

    property var agent: null

    function init() {
        agent = agents.createObject(test)
    }

    function cleanup() {
        agent.destroy()
        tryVerify(() => Plasma5Support.Sources.all.length === 0)
    }

    // The sources with a command that hasn't ended.
    function running() {
        return Plasma5Support.Sources.all.filter(source => source.connected.length > 0)
    }

    function end(source, reply) {
        source.newData(source.connected[0], { "stdout": JSON.stringify(reply), "exit code": 0 })
    }

    function test_no_source_keeps_the_names_of_commands_that_ended() {
        for (let i = 1; i <= 5; i++) {
            tryVerify(() => running().length === 1)
            verify(running()[0].names[0].indexOf("'widget'") > 0)
            end(running()[0], { ok: true, revision: String(i), devices: [] })
            compare(agent.status.revision, String(i))
            // One stays, so Plasma keeps its engine loaded.
            tryVerify(() => Plasma5Support.Sources.all.length === 1)
            compare(Plasma5Support.Sources.all[0].engine, "executable")
            compare(Plasma5Support.Sources.all[0].names.length, 0)
        }
    }

    function test_each_command_gets_its_own_answer() {
        const answers = []
        verify(agent.run(["widget", "ring"], reply => answers.push("ring " + reply.error)) !== "")
        verify(agent.run(["widget", "open"], reply => answers.push("open " + reply.error)) !== "")
        const of = word => running().find(source => source.connected[0].indexOf("'" + word + "'") > 0)
        compare(running().length, 3)
        // Not the end yet.
        of("open").newData(of("open").connected[0], {})
        compare(answers.length, 0)
        end(of("open"), { ok: false, error: "a" })
        end(of("ring"), { ok: false, error: "b" })
        compare(answers, ["open a", "ring b"])
        compare(agent.status, null)
        compare(running().length, 1)
    }

    function test_stopped_it_lets_go_of_its_command_and_takes_no_late_answer() {
        const old = running()[0]
        const name = old.connected[0]
        agent.active = false
        compare(running().length, 0)
        old.newData(name, { "stdout": "{\"ok\":true,\"revision\":\"old\",\"devices\":[]}", "exit code": 0 })
        compare(agent.status, null)
        tryVerify(() => Plasma5Support.Sources.all.length === 1)
        agent.active = true
        compare(running().length, 1)
        verify(running()[0] !== old)
    }

    function test_notifications_are_asked_for_once_nectarlink_is_known_to_have_them() {
        const asks = () => running()[0].connected[0].indexOf("'--notifications'") > 0
        agent.notifications = true
        verify(!asks(), "not known yet")
        end(running()[0], { ok: true, api: 3, revision: "1", devices: [] })
        tryVerify(() => running().length === 1)
        verify(!asks(), "too old")
        end(running()[0], { ok: true, api: 4, revision: "2", devices: [] })
        tryVerify(() => running().length === 1)
        verify(asks())
        agent.notifications = false
        compare(running().length, 1)
        verify(!asks())
    }

    function test_too_long_a_command_isnt_run() {
        compare(agent.run(["x".repeat(100001)], () => {}), "")
        compare(running().length, 1)
    }
}
