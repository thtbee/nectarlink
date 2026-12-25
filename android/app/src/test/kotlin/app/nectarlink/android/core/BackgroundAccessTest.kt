// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.pm.PackageInstaller
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundAccessTest {
    @Test
    fun androidRestrictsOnlyAnAppInstalledFromAFile() {
        assertTrue(BackgroundAccess.restrictsSettings(PackageInstaller.PACKAGE_SOURCE_LOCAL_FILE))
        assertTrue(BackgroundAccess.restrictsSettings(PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE))
        assertFalse(BackgroundAccess.restrictsSettings(PackageInstaller.PACKAGE_SOURCE_STORE))
        assertFalse(BackgroundAccess.restrictsSettings(PackageInstaller.PACKAGE_SOURCE_OTHER))
        assertFalse(BackgroundAccess.restrictsSettings(PackageInstaller.PACKAGE_SOURCE_UNSPECIFIED))
        assertFalse(BackgroundAccess.restrictsSettings(null))
    }
}
