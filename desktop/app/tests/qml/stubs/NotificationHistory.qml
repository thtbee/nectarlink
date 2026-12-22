// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust NotificationHistory in QML tests.
ListModel {
    property string search: ""
}
