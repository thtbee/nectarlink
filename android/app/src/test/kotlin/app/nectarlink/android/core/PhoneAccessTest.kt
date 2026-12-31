// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import java.lang.reflect.Modifier
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneAccessTest {
    /** Each field is something else than a [CoreState] starts with. */
    private val access = PhoneAccess(
        notificationAccess = true,
        backgroundUnrestricted = false,
        closedOften = true,
        companionAssociated = true,
        photoAccess = true,
        photoPartialAccess = true,
        callAccess = true,
        contactsAccess = true,
        smsAccess = true,
        overlayAccess = true,
        inputAccess = true,
        assistBlocked = true,
        harmonyNext = true,
        elevated = true,
        romServiceAvailable = true,
        romServiceCapabilities = 5L,
        dndAccess = true,
        writeSettingsAccess = true,
        storageAllFilesAccess = true,
        storageSafFolders = listOf("DCIM"),
        localNetwork = false,
    )

    private fun CoreState.shows(name: String): Any? =
        CoreState::class.java.getDeclaredField(name).apply { isAccessible = true }.get(this)

    @Test
    fun everythingReadIsShown() {
        val before = CoreState()
        val after = before.withAccess(access)
        val fields = PhoneAccess::class.java.declaredFields.filter { !it.isSynthetic && !Modifier.isStatic(it.modifiers) }
        assertTrue(fields.isNotEmpty())
        for (field in fields) {
            field.isAccessible = true
            val read = field.get(access)
            assertNotEquals("${field.name} proves nothing here", before.shows(field.name), read)
            assertEquals(field.name, read, after.shows(field.name))
        }
    }

    @Test
    fun aPcsWishToTypeHereStandsUntilItsAllowedOrCantBe() {
        val asked = CoreState(remoteInputRequested = true)
        val neither = access.copy(inputAccess = false, assistBlocked = false)
        assertTrue(asked.withAccess(neither).remoteInputRequested)
        assertFalse(asked.withAccess(neither.copy(inputAccess = true)).remoteInputRequested)
        assertFalse(asked.withAccess(neither.copy(assistBlocked = true)).remoteInputRequested)
    }
}
