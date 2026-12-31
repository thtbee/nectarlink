// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The device the pages show. It goes by the ID the app keeps, never by a row:
// when the list is sorted again, the rows and the row that's selected change
// one after the other, and in between that row is another device's.
QtObject {
    readonly property string deviceId: DeviceList.count > 0 ? AppController.selectedDeviceId : ""
    // Read again whenever the rows change (revision): a rename keeps the ID
    // and the count, and these calls alone wouldn't notice.
    readonly property string name: DeviceList.revision >= 0
        ? DeviceList.deviceNameAt(DeviceList.rowOf(deviceId)) : ""
}
