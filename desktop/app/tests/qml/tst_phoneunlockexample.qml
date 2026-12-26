// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import Quickshell.Services.Pam

// The lock screen example of the guide (docs/guide/examples/PhoneUnlock.qml), with
// stand-ins for Quickshell.
TestCase {
    id: test
    name: "PhoneUnlockExample"

    property var example: null
    property var checking: null
    property var waiting: null
    property var pam: null

    SignalSpy {
        id: opened
        signalName: "authenticated"
    }

    function init() {
        const component = Qt.createComponent("../../../../docs/guide/examples/PhoneUnlock.qml");
        compare(component.status, Component.Ready, component.errorString());
        example = component.createObject(test, { locked: false });
        verify(example);
        for (let i = 0; i < example.data.length; i++) {
            const item = example.data[i];
            if (item.config !== undefined)
                pam = item;
            else if (String(item.command).includes("--linux-unlock-wait"))
                waiting = item;
            else
                checking = item;
        }
        verify(checking && waiting && pam);
        opened.target = example;
        opened.clear();
    }

    function cleanup() {
        opened.target = null;
        example.destroy();
    }

    function lock() {
        example.locked = true;
        verify(checking.running);
        checking.running = false;
        checking.exited(0);
        verify(example.available);
    }

    function test_the_phone_starts_an_unlock_only_while_its_locked() {
        verify(!waiting.running);
        lock();
        verify(waiting.running, "it waits for the phone while it's locked");
        compare(pam.starts, 0, "and asks for nothing by itself");
        waiting.stdout.read("start");
        compare(pam.starts, 1);
        compare(pam.config, "nectarlink-phone-lock");
        verify(example.pending);
        waiting.stdout.read("start");
        compare(pam.starts, 1, "one attempt at a time");

        pam.completed(PamResult.Failed);
        verify(!example.pending);
        verify(example.message.length > 0);
        compare(opened.count, 0);

        waiting.stdout.read("start");
        compare(pam.starts, 2, "the phone may try again");
        pam.completed(PamResult.Success);
        compare(opened.count, 1);

        example.locked = false;
        verify(!waiting.running, "unlocked: the phone can't start anything");
        waiting.stdout.read("start");
        compare(pam.starts, 2);
    }

    function test_only_a_start_starts() {
        lock();
        waiting.stdout.read("");
        waiting.stdout.read("stop");
        compare(pam.starts, 0);
    }

    function test_without_an_enrolled_phone_nothing_waits() {
        example.locked = true;
        checking.running = false;
        checking.exited(1);
        verify(!example.available);
        verify(!waiting.running);
        example.start();
        compare(pam.starts, 0);
    }

    function test_the_password_ends_an_attempt() {
        lock();
        example.start();
        compare(pam.starts, 1);
        example.cancel();
        compare(pam.aborts, 1);
        pam.completed(PamResult.Success);
        compare(opened.count, 0, "too late");
        verify(waiting.running, "the phone can still start the next one");
    }
}
