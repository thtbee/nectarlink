// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android

import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.Tokens
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CompanionAndMigrationTest {

    @Test
    fun `z-base-32 decodes like the core encodes device IDs`() {
        // The z-base-32 specification's own example.
        assertArrayEquals(
            byteArrayOf(0xF0.toByte(), 0xBF.toByte(), 0xC7.toByte()),
            PcCompanion.decodeZBase32("6n9hq"),
        )
        // The device ID whose 32 bytes are 0, 1, 2 ... 31, as the core writes it
        // (pinned on the Rust side in core/nectarlink-protocol/src/id.rs).
        assertArrayEquals(
            ByteArray(32) { it.toByte() },
            PcCompanion.decodeZBase32("yyyoryarywdyqnyjbefoadeqbhebnrounoktcfaadrpbs8y7daxo"),
        )
        assertEquals(null, PcCompanion.decodeZBase32("not-an-id"))
    }

    @Test
    fun `the scan filter matches the beacon a PC broadcasts for its device ID`() {
        // What desktop/app/src/win/ble_beacon.rs broadcasts: the magic, then the
        // ID's first 8 bytes, here A5 3C 00 FF 12 34 56 78, which no hex reading of
        // the ID could produce.
        val id = "ww6yb9a1gtm8tgw4ukpjigw4ukpjigw4ukpjigw4ukpjigw4ukpy"
        val broadcast = PcCompanion.BEACON_MAGIC + byteArrayOf(
            0xA5.toByte(), 0x3C, 0x00, 0xFF.toByte(), 0x12, 0x34, 0x56, 0x78,
        )
        assertArrayEquals(broadcast, PcCompanion.buildBeaconPayload(id))
        assertArrayEquals(broadcast, PcCompanion.buildBeaconPayload(id.uppercase()))

        val maskWithId = PcCompanion.buildBeaconMask(hasDeviceId = true)
        assertEquals(13, maskWithId.size)
        assertTrue(maskWithId.all { it == 0xFF.toByte() })

        // Not a device ID: match any NectarLink PC.
        assertArrayEquals(PcCompanion.BEACON_MAGIC, PcCompanion.buildBeaconPayload("abcd"))
        assertArrayEquals(PcCompanion.BEACON_MAGIC, PcCompanion.buildBeaconPayload("0123456789abcdef-fedcba9876543210"))
        assertArrayEquals(PcCompanion.BEACON_MAGIC, PcCompanion.buildBeaconPayload(null))
        val maskWithoutId = PcCompanion.buildBeaconMask(hasDeviceId = false)
        assertEquals(5, maskWithoutId.size)
        assertTrue(maskWithoutId.all { it == 0xFF.toByte() })
    }

    @Test
    fun `setting up a PC looks for its rotating beacon, or an older PC's fixed one`() {
        val frames = listOf(ByteArray(13) { 1 }, ByteArray(13) { 2 }, ByteArray(13) { 3 })
        val filters = PcCompanion.associationFilters(frames, "ww6yb9a1gtm8tgw4ukpjigw4ukpjigw4ukpjigw4ukpjigw4ukpy")
        assertEquals(3, filters.size)
        frames.zip(filters).forEach { (frame, filter) ->
            assertArrayEquals(frame, filter.first)
            assertTrue(filter.second.size == 13 && filter.second.all { it == 0xFF.toByte() })
        }
        // A PC that never gave a secret (an older version): its fixed beacon, as before.
        val id = "ww6yb9a1gtm8tgw4ukpjigw4ukpjigw4ukpjigw4ukpjigw4ukpy"
        val legacy = PcCompanion.associationFilters(emptyList(), id).single()
        assertArrayEquals(PcCompanion.buildBeaconPayload(id), legacy.first)
        assertEquals(13, legacy.second.size)
        // Anything malformed from the core is left out.
        assertEquals(1, PcCompanion.associationFilters(listOf(ByteArray(5)), null).size)
        assertArrayEquals(PcCompanion.BEACON_MAGIC, PcCompanion.associationFilters(listOf(ByteArray(5)), null)[0].first)
    }

    @Test
    fun `setting up a Mac also looks for its rotating beacon UUIDs`() {
        val uuids = listOf("0f1e2d3c-4b5a-4987-a654-3210fedcba98", "11111111-2222-4333-8444-555555555555")
        assertEquals(uuids.map(java.util.UUID::fromString), PcCompanion.associationUuids(uuids))
        // Other PCs have none; anything malformed is left out, and a repeat counts once.
        assertTrue(PcCompanion.associationUuids(emptyList()).isEmpty())
        assertEquals(1, PcCompanion.associationUuids(listOf("not-a-uuid", uuids[0], uuids[0].uppercase())).size)
    }

    @Test
    fun `the phone asks for the beacon while setting up and once set up`() {
        assertTrue(PcCompanion.wantsBeacon(associated = true, setupUntilMs = 0, nowMs = 5_000))
        assertTrue(PcCompanion.wantsBeacon(associated = false, setupUntilMs = 10_000, nowMs = 5_000))
        assertFalse(PcCompanion.wantsBeacon(associated = false, setupUntilMs = 10_000, nowMs = 10_000))
        assertFalse(PcCompanion.wantsBeacon(associated = false, setupUntilMs = 0, nowMs = 5_000))
    }

    @Test
    fun `a new install starts with Bloom and a phone that used the app before keeps Graphite`() {
        assertEquals("bloom", Preferences.firstTheme(usedBefore = false))
        assertEquals("graphite", Preferences.firstTheme(usedBefore = true))
    }

    @Test
    fun `Preferences sanitizeAppearance falls back on unknown legacy theme, mode, and seed values`() {
        val legacy = Preferences.sanitizeAppearance(
            theme = "sepia",
            mode = "neon",
            seed = "cyberpunk",
            dynamicColor = false,
        )
        assertEquals("bloom", legacy.theme)
        assertEquals("system", legacy.mode)
        assertEquals(Tokens.DEFAULT_SEED, legacy.seed)
        assertFalse(legacy.dynamicColor)

        val empty = Preferences.sanitizeAppearance(
            Appearance(theme = "", mode = "", seed = "", dynamicColor = true),
        )
        assertEquals("bloom", empty.theme)
        assertEquals("system", empty.mode)
        assertEquals(Tokens.DEFAULT_SEED, empty.seed)
        assertTrue(empty.dynamicColor)

        val valid = Preferences.sanitizeAppearance(
            theme = "graphite",
            mode = "dark",
            seed = "ocean",
            dynamicColor = false,
        )
        assertEquals("graphite", valid.theme)
        assertEquals("dark", valid.mode)
        assertEquals("ocean", valid.seed)
        assertFalse(valid.dynamicColor)
    }

    @Test
    fun `The direction is the language's own unless left to right`() {
        assertEquals("", Appearance().direction)
        assertEquals("", Preferences.sanitizeAppearance(theme = null, mode = null, seed = null).direction)
        for ((saved, kept) in listOf("" to "", "ltr" to "ltr", "rtl" to "", "LTR" to "")) {
            assertEquals(saved, kept, Preferences.sanitizeAppearance(Appearance(direction = saved)).direction)
        }
    }
}
