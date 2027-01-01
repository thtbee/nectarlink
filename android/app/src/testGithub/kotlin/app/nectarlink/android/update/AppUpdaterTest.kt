// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class AppUpdaterTest {
    @Test
    fun versionsCompare() {
        assertTrue(AppUpdater.isNewer("0.1.0", "0.0.1"))
        assertTrue(AppUpdater.isNewer("1.0", "0.9.9"))
        assertTrue(AppUpdater.isNewer("0.2.0", "0.2.0-beta.1"))
        assertTrue(AppUpdater.isNewer("0.2.0-beta.2", "0.2.0-beta.1"))
        assertFalse(AppUpdater.isNewer("0.0.1", "0.0.1"))
        assertFalse(AppUpdater.isNewer("0.0.1", "0.1.0"))
        assertFalse(AppUpdater.isNewer("garbage", "0.1.0"))
        assertFalse(AppUpdater.isNewer("0.1.0-", "0.0.1"))
    }

    @Test
    fun nightliesSortByNumberBetweenReleases() {
        // Numbers, not text: 10 comes after 9.
        assertTrue(AppUpdater.isNewer("0.1.5-nightly.10", "0.1.5-nightly.9"))
        assertFalse(AppUpdater.isNewer("0.1.5-nightly.9", "0.1.5-nightly.10"))
        assertTrue(AppUpdater.isNewer("0.1.5-nightly.1", "0.1.4"))
        assertTrue(AppUpdater.isNewer("0.1.5", "0.1.5-nightly.42"))
        assertFalse(AppUpdater.isNewer("0.1.5-nightly.42", "0.1.5"))
        assertEquals(0, AppUpdater.compareVersions("0.1.5+abc", "0.1.5+def"))
        assertEquals(42, AppUpdater.nightlyBuild("0.1.5-nightly.42"))
        assertNull(AppUpdater.nightlyBuild("0.1.5"))
        assertNull(AppUpdater.nightlyBuild("0.2.0-beta.1"))
    }

    private fun feed(channel: String, version: String, files: String): org.json.JSONObject = org.json.JSONObject(
        """{"schema":1,"channel":"$channel","version":"$version","name":"Amber Clover",
            "notes":"https://github.com/thtbee/nectarlink/releases/tag/v$version","files":[$files]}""",
    )

    private fun apk(version: String, url: String = "https://github.com/thtbee/nectarlink/releases/download/v$version/Nectarlink-$version-android.apk") =
        """{"name":"Nectarlink-$version-android.apk","url":"$url","sha256":"${"A".repeat(64)}","size":1}"""

    @Test
    fun aGoodFeedGivesAnUpdateWithItsHashAndName() {
        val checked = AppUpdater.checkedFeed(feed("nightly", "0.1.5-nightly.7", apk("0.1.5-nightly.7")), AppUpdater.Channel.Nightly)
        val update = AppUpdater.feedUpdate(checked, "0.1.5-nightly.6")!!
        assertEquals("0.1.5-nightly.7", update.version)
        assertEquals("a".repeat(64), update.sha256)
        assertEquals("Amber Clover", update.name)
        // Not newer: nothing to install.
        assertNull(AppUpdater.feedUpdate(checked, "0.1.5-nightly.7"))
    }

    @Test
    fun thePhonesOwnApkIsPickedAndTheOneForEveryPhoneOtherwise() {
        val version = "0.1.8"
        fun file(ending: String) =
            """{"name":"Nectarlink-$version-android$ending.apk","url":"https://github.com/thtbee/nectarlink/releases/download/v$version/Nectarlink-$version-android$ending.apk","sha256":"${"a".repeat(64)}","size":1}"""
        fun picked(files: List<String>, vararg abis: String) =
            AppUpdater.feedUpdate(feed("stable", version, files.joinToString(",")), "0.1.7", abis.toList())?.apkName

        val all = listOf(file("-arm64-v8a"), file("-armeabi-v7a"), file(""))
        assertEquals("Nectarlink-0.1.8-android-arm64-v8a.apk", picked(all, "arm64-v8a", "armeabi-v7a", "armeabi"))
        assertEquals("Nectarlink-0.1.8-android-armeabi-v7a.apk", picked(all, "armeabi-v7a", "armeabi"))
        assertEquals("Nectarlink-0.1.8-android.apk", picked(all, "x86_64"))
        // A release from before they were split, and an app that knows nothing of them.
        assertEquals("Nectarlink-0.1.8-android.apk", picked(listOf(file("")), "arm64-v8a"))
        assertEquals("Nectarlink-0.1.8-android.apk", picked(all))
        assertNull(picked(listOf(file("-arm64-v8a")), "x86_64"))
    }

    @Test
    fun feedsMustMatchTheirChannel() {
        fun fails(block: () -> Unit) = assertTrue(runCatching(block).isFailure)
        fails { AppUpdater.checkedFeed(feed("stable", "0.1.5-nightly.7", ""), AppUpdater.Channel.Nightly) }
        fails { AppUpdater.checkedFeed(feed("nightly", "0.1.5", ""), AppUpdater.Channel.Nightly) }
        fails { AppUpdater.checkedFeed(feed("stable", "latest", ""), AppUpdater.Channel.Stable) }
        fails { AppUpdater.checkedFeed(feed("stable", "0.1.5", "").put("schema", 2), AppUpdater.Channel.Stable) }
    }

    @Test
    fun filesFromElsewhereAreDropped() {
        val files = listOf(
            apk("0.1.5", url = "https://evil.example/Nectarlink-0.1.5-android.apk"),
            apk("0.1.5", url = "https://github.com/thtbee/nectarlink/releases/download/../../x.apk"),
        ).joinToString(",")
        val checked = AppUpdater.checkedFeed(feed("stable", "0.1.5", files), AppUpdater.Channel.Stable)
        assertEquals(0, checked.getJSONArray("files").length())
        assertNull(AppUpdater.feedUpdate(checked, "0.1.4"))
    }

    @Test
    fun aFeedNamesOnlyThisProjectsReleases() {
        fun checked(url: String) = AppUpdater.checkedFeed(feed("stable", "0.1.5", apk("0.1.5", url)), AppUpdater.Channel.Stable)
        for (owner in listOf("thtbee", "offhive")) {
            val ours = "https://github.com/$owner/nectarlink/releases/download/v0.1.5/Nectarlink-0.1.5-android.apk"
            assertEquals(ours, AppUpdater.feedUpdate(checked(ours), "0.1.4")?.apkUrl)
            for (bad in listOf(
                "http://github.com/$owner/nectarlink/releases/download/v0.1.5/x.apk",
                "https://github.com.evil.example/$owner/nectarlink/releases/download/v0.1.5/x.apk",
                "https://github.com/an-owner/$owner/nectarlink/releases/download/v0.1.5/x.apk",
                "https://github.com/$owner-x/nectarlink/releases/download/v0.1.5/x.apk",
                "https://github.com/x$owner/nectarlink/releases/download/v0.1.5/x.apk",
                "https://github.com/$owner/nectarlink.evil/releases/download/v0.1.5/x.apk",
                "https://github.com/$owner/nectarlink/releases/download/../x.apk",
                "https://github.com/$owner/nectarlink/raw/main/x.apk",
            )) {
                assertEquals(bad, 0, checked(bad).getJSONArray("files").length())
            }
        }
        val other = "https://github.com/an-owner/nectarlink/releases/download/v0.1.5/x.apk"
        assertEquals(0, checked(other).getJSONArray("files").length())
    }

    @Test
    fun theNotesOpenAtEitherAddressOfTheProjectAndNowhereElse() {
        fun notes(given: String) =
            AppUpdater.checkedFeed(feed("stable", "0.1.5", "").put("notes", given), AppUpdater.Channel.Stable).getString("notes")
        for (owner in listOf("thtbee", "offhive")) {
            val ours = "https://github.com/$owner/nectarlink/releases/tag/v0.1.5"
            assertEquals(ours, notes(ours))
        }
        for (bad in listOf("", "https://github.com/an-owner/nectarlink/releases", "https://github.com/offhive/nectarlink.evil/x")) {
            assertEquals("https://github.com/offhive/nectarlink/releases", notes(bad))
        }
    }

    @Test
    fun scheduledChecksFollowTheChannelAndStopWhenTurnedOff() {
        val minute = 60L * 1000
        val hour = 60 * minute
        val now = 100 * 24 * hour
        assertTrue(AppUpdater.checkDue(true, AppUpdater.Channel.Stable, lastCheck = now - 24 * hour, now = now))
        assertFalse(AppUpdater.checkDue(true, AppUpdater.Channel.Stable, lastCheck = now - 23 * hour, now = now))
        assertTrue(AppUpdater.checkDue(true, AppUpdater.Channel.Nightly, lastCheck = now - hour, now = now))
        assertFalse(AppUpdater.checkDue(true, AppUpdater.Channel.Nightly, lastCheck = now - 59 * minute, now = now))
        assertTrue("never checked", AppUpdater.checkDue(true, AppUpdater.Channel.Stable, lastCheck = 0, now = now))
        // Off: never due, however long ago the last check was.
        assertFalse(AppUpdater.checkDue(false, AppUpdater.Channel.Stable, lastCheck = 0, now = now))
        assertFalse(AppUpdater.checkDue(false, AppUpdater.Channel.Nightly, lastCheck = now - 30 * 24 * hour, now = now))
        // A clock set back doesn't stop them.
        assertTrue(AppUpdater.checkDue(true, AppUpdater.Channel.Stable, lastCheck = now + 48 * hour, now = now))
    }

    @Test
    fun availableNotificationRespectsAutoUpdatesStoreAndDeduplication() {
        // Auto off + new version on GitHub build -> notify.
        assertTrue(
            AppUpdater.shouldNotifyAvailable(
                store = "github",
                enabled = true,
                autoInstall = false,
                version = "0.1.7-nightly.8",
                lastNotifiedVersion = null,
            ),
        )
        // Same version again -> no.
        assertFalse(
            AppUpdater.shouldNotifyAvailable(
                store = "github",
                enabled = true,
                autoInstall = false,
                version = "0.1.7-nightly.8",
                lastNotifiedVersion = "0.1.7-nightly.8",
            ),
        )
        // Newer version replaces the earlier notification -> notify.
        assertTrue(
            AppUpdater.shouldNotifyAvailable(
                store = "github",
                enabled = true,
                autoInstall = false,
                version = "0.1.7-nightly.9",
                lastNotifiedVersion = "0.1.7-nightly.8",
            ),
        )
        // Auto on -> no.
        assertFalse(
            AppUpdater.shouldNotifyAvailable(
                store = "github",
                enabled = true,
                autoInstall = true,
                version = "0.1.7-nightly.9",
                lastNotifiedVersion = null,
            ),
        )
        // Play and F-Droid builds never notify (their stores update the app).
        assertFalse(
            AppUpdater.shouldNotifyAvailable(
                store = "play",
                enabled = true,
                autoInstall = false,
                version = "0.1.7-nightly.9",
                lastNotifiedVersion = null,
            ),
        )
        assertFalse(
            AppUpdater.shouldNotifyAvailable(
                store = "fdroid",
                enabled = true,
                autoInstall = false,
                version = "0.1.7-nightly.9",
                lastNotifiedVersion = null,
            ),
        )
        // Debug / self-update disabled -> no.
        assertFalse(
            AppUpdater.shouldNotifyAvailable(
                store = "github",
                enabled = false,
                autoInstall = false,
                version = "0.1.7-nightly.9",
                lastNotifiedVersion = null,
            ),
        )
    }

    @Test
    fun recheckOnTapTakesNewerBuildAndFallsBackWhenOffline() {
        val old = AppUpdater.Update(
            version = "0.1.7-nightly.8",
            notesUrl = "https://github.com/thtbee/nectarlink/releases/tag/v0.1.7-nightly.8",
            apkUrl = "https://github.com/thtbee/nectarlink/releases/download/v0.1.7-nightly.8/Nectarlink-0.1.7-nightly.8-android.apk",
            apkName = "Nectarlink-0.1.7-nightly.8-android.apk",
            sha256 = "a".repeat(64),
        )
        val newer = old.copy(
            version = "0.1.7-nightly.9",
            notesUrl = "https://github.com/thtbee/nectarlink/releases/tag/v0.1.7-nightly.9",
            apkUrl = "https://github.com/thtbee/nectarlink/releases/download/v0.1.7-nightly.9/Nectarlink-0.1.7-nightly.9-android.apk",
            apkName = "Nectarlink-0.1.7-nightly.9-android.apk",
            sha256 = "b".repeat(64),
        )

        fun latest(update: AppUpdater.Update?, outdated: Boolean = false) = AppUpdater.Latest(update, outdated)
        fun choice(answer: () -> AppUpdater.Latest) = AppUpdater.resolveInstallUpdate(old, fetchLatest = answer)

        assertEquals(AppUpdater.InstallChoice.Install(newer, refreshed = true), choice { latest(newer) })

        var sawError = false
        val offline = AppUpdater.resolveInstallUpdate(old, onError = { sawError = true }) { throw IOException("offline") }
        assertEquals(AppUpdater.InstallChoice.Install(old, refreshed = false), offline)
        assertTrue(sawError)

        // Not offered any more, or not signed: it doesn't install.
        assertEquals(AppUpdater.InstallChoice.Refuse(AppUpdater.Reason.Withdrawn), choice { latest(null) })
        assertEquals(
            AppUpdater.InstallChoice.Refuse(AppUpdater.Reason.Unverified),
            choice { throw AppUpdater.UnverifiedFeed() },
        )
        // Only an old copy of the feed came: that says nothing about this build.
        assertEquals(AppUpdater.InstallChoice.Install(old, refreshed = false), choice { latest(null, outdated = true) })
    }

    @Test
    fun theChannelComesFromTheVersion() {
        assertEquals(AppUpdater.Channel.Nightly, AppUpdater.channelOf("0.1.5-nightly.3"))
        assertEquals(AppUpdater.Channel.Stable, AppUpdater.channelOf("0.1.5"))
        assertFalse(AppUpdater.isPlainName("../x.apk"))
        assertTrue(AppUpdater.isPlainName("Nectarlink-0.1.5-android.apk"))
    }

    @Test
    fun readsTheFullSizeFromContentRange() {
        assertEquals(49_362_916L, AppUpdater.rangeTotal("bytes 1048576-49362915/49362916"))
        assertNull(AppUpdater.rangeTotal("bytes 0-99/*"))
        assertNull(AppUpdater.rangeTotal(null))
        assertNull(AppUpdater.rangeTotal("garbage"))
    }

    private val now = 1_800_000_000L
    private val day = 24L * 3600

    private fun stamp(seq: Long, signedAt: Long = seq) = AppUpdater.Stamp(seq, signedAt)

    @Test
    fun aFeedSaysWhenItWasSigned() {
        val stamped = feed("nightly", "0.1.7-nightly.3", apk("0.1.7-nightly.3")).put("seq", now).put("signed_at", now + 1)
        val checked = AppUpdater.checkedFeed(stamped, AppUpdater.Channel.Nightly)
        assertEquals(AppUpdater.Stamp(now, now + 1), AppUpdater.stampOf(checked))
        // Feeds from before stamps, and stamps that aren't whole seconds, have none.
        assertEquals(AppUpdater.Stamp(null, null), AppUpdater.stampOf(feed("stable", "0.1.6", "")))
        val odd = feed("stable", "0.1.6", "").put("seq", "12").put("signed_at", 1.5)
        assertEquals(AppUpdater.Stamp(null, null), AppUpdater.stampOf(odd))
        assertEquals(AppUpdater.Stamp(null, null), AppUpdater.stampOf(feed("stable", "0.1.6", "").put("seq", -1)))
        // Parsed from text, as a feed is: a stamp past 2038 is a Long.
        val text = """{"seq":4102444800,"signed_at":4102444800}"""
        assertEquals(AppUpdater.Stamp(4_102_444_800L, 4_102_444_800L), AppUpdater.stampOf(org.json.JSONObject(text)))
    }

    @Test
    fun aFeedOlderThanOneTakenIsRefused() {
        val max = AppUpdater.NIGHTLY_MAX_AGE
        assertEquals(AppUpdater.Freshness.Replayed(now - 60, now), AppUpdater.freshness(stamp(now - 60), now, now, max))
        // The same feed again, or a newer one: news.
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(now), now, now, max))
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(now + 5), now, now, max))
        // Nothing taken yet: anything goes.
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(1, now), null, now, max))
        // A replay is said before staleness.
        assertEquals(
            AppUpdater.Freshness.Replayed(now - 400 * day, now),
            AppUpdater.freshness(stamp(now - 400 * day), now, now, AppUpdater.STABLE_MAX_AGE),
        )
    }

    @Test
    fun aFeedSignedLongAgoIsNoUpdateKnown() {
        val stable = AppUpdater.maxAgeSeconds(AppUpdater.Channel.Stable)
        val nightly = AppUpdater.maxAgeSeconds(AppUpdater.Channel.Nightly)
        assertEquals(180 * day, stable)
        assertEquals(60 * day, nightly)
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(now - 179 * day), null, now, stable))
        assertEquals(AppUpdater.Freshness.Stale(181), AppUpdater.freshness(stamp(now - 181 * day), null, now, stable))
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(now - 59 * day), null, now, nightly))
        assertEquals(AppUpdater.Freshness.Stale(61), AppUpdater.freshness(stamp(now - 61 * day), null, now, nightly))
        // A phone clock behind the signer's: nothing is stale.
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(stamp(now + day), null, now, nightly))
    }

    @Test
    fun unstampedFeedAcceptedOnlyBeforeStampedSeenAndHighestOnlyGrows() {
        val none = AppUpdater.Stamp(null, null)
        // Before any stamped feed has been taken, an unstamped feed is still accepted.
        assertEquals(AppUpdater.Freshness.Fresh, AppUpdater.freshness(none, null, now, AppUpdater.NIGHTLY_MAX_AGE))
        // Once a highest sequence number exists, a missing seq is refused (even if signedAt is set or old).
        assertEquals(AppUpdater.Freshness.Replayed(0L, now), AppUpdater.freshness(none, now, now, AppUpdater.NIGHTLY_MAX_AGE))
        assertEquals(
            AppUpdater.Freshness.Replayed(0L, now),
            AppUpdater.freshness(AppUpdater.Stamp(null, now), now, now, AppUpdater.NIGHTLY_MAX_AGE),
        )
        assertEquals(
            AppUpdater.Freshness.Replayed(0L, now),
            AppUpdater.freshness(AppUpdater.Stamp(null, now - 100 * day), now, now, AppUpdater.NIGHTLY_MAX_AGE),
        )
        assertEquals(now, AppUpdater.highestAfter(none, now))
        assertNull(AppUpdater.highestAfter(none, null))
        assertEquals(now, AppUpdater.highestAfter(stamp(now), null))
        assertEquals(now + 1, AppUpdater.highestAfter(stamp(now + 1), now))
        assertEquals(now, AppUpdater.highestAfter(stamp(now - 1), now))
    }
}
