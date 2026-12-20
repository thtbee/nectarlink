// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings, Connection: doctor, network, API and logs.
SettingsSection {
    required property Item page
    required property OnDemand networkInterfaceSheet
    required property Loader relaySheet
    required property OnDemand logSheet
}
