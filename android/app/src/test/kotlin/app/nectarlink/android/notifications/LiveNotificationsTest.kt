// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import app.nectarlink.core.LivePoint
import app.nectarlink.core.LiveSegment
import app.nectarlink.core.Notification
import app.nectarlink.core.NotificationLive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LiveNotificationsTest {

    private fun liveNote(
        key: String = "0|com.ubercab|1",
        progress: UInt = 30u,
        max: UInt = 100u,
        indeterminate: Boolean = false,
        chip: String? = "5 min",
    ): Notification = Notification(
        key = key,
        app = "com.ubercab",
        appName = "Uber",
        title = "Your driver is on the way",
        text = "Arriving in 5 min",
        sub = null,
        `when` = 1_700_000_000_000L,
        actions = emptyList(),
        silent = true,
        icon = null,
        image = null,
        live = NotificationLive(
            progress = if (indeterminate) null else progress,
            max = if (indeterminate) null else max,
            indeterminate = indeterminate,
            chip = chip,
            segments = emptyList(),
            points = emptyList(),
            chronometer = false,
            countdown = false,
        ),
    )

    @Test
    fun `rate limiter delivers first live post immediately and coalesces burst within 1s`() {
        var now = 1_000L
        val scheduled = mutableListOf<Pair<Runnable, Long>>()
        val delivered = mutableListOf<Notification>()

        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            nowMs = { now },
            schedule = { r, delayMs -> scheduled += r to delayMs },
            unschedule = { r -> scheduled.removeAll { it.first === r } },
            deliver = { delivered += it },
        )

        // First post goes out immediately with zero scheduled timers.
        limiter.onPosted(liveNote(progress = 10u))
        assertEquals(1, delivered.size)
        assertEquals(10u, delivered.last().live?.progress)
        assertEquals(0, limiter.pendingCountForTest())
        assertTrue(scheduled.isEmpty())

        // Rapid updates at +100ms, +250ms, +600ms coalesce into one scheduled runnable.
        now = 1_100L
        limiter.onPosted(liveNote(progress = 20u))
        now = 1_250L
        limiter.onPosted(liveNote(progress = 35u))
        now = 1_600L
        limiter.onPosted(liveNote(progress = 50u))

        assertEquals(1, delivered.size)
        assertEquals(1, limiter.pendingCountForTest())
        assertEquals(1, scheduled.size)
        assertEquals(900L, scheduled.single().second)

        // When the timer fires at +1000ms, only the latest state (50%) is sent.
        now = 2_000L
        val task = scheduled.removeAt(0).first
        task.run()

        assertEquals(2, delivered.size)
        assertEquals(50u, delivered.last().live?.progress)
        assertEquals(0, limiter.pendingCountForTest())
    }

    @Test
    fun `rate limiter delivers 100 percent completion immediately and cancels pending timer`() {
        var now = 5_000L
        val scheduled = mutableListOf<Runnable>()
        val delivered = mutableListOf<Notification>()

        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            nowMs = { now },
            schedule = { r, _ -> scheduled += r },
            unschedule = { r -> scheduled.remove(r) },
            deliver = { delivered += it },
        )

        limiter.onPosted(liveNote(progress = 40u))
        now = 5_200L
        limiter.onPosted(liveNote(progress = 80u))
        assertEquals(1, scheduled.size)

        // Reaching 100% within the window flushes immediately and cancels the timer.
        now = 5_350L
        limiter.onPosted(liveNote(progress = 100u))
        assertEquals(2, delivered.size)
        assertEquals(100u, delivered.last().live?.progress)
        assertTrue(scheduled.isEmpty())
        assertEquals(0, limiter.pendingCountForTest())
    }

    private fun plainNote(text: String, silent: Boolean, key: String = "0|com.cloud|7"): Notification = Notification(
        key = key,
        app = "com.cloud",
        appName = "Cloud",
        title = "Backing up",
        text = text,
        sub = null,
        `when` = 1_700_000_000_000L,
        actions = emptyList(),
        silent = silent,
        icon = null,
        image = null,
        live = null,
    )

    @Test
    fun `an update waits as long as its turn is away`() {
        var now = 20_000L
        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            nowMs = { now },
            schedule = { _, _ -> },
            unschedule = {},
            deliver = {},
        )
        assertEquals("nothing sent yet", 0L, limiter.waitFor("0|com.cloud|7"))
        limiter.onPosted(plainNote("1 of 9", silent = true))
        now += 500
        assertEquals(1_500L, limiter.waitFor("0|com.cloud|7"))
        now += 5_000
        assertEquals(0L, limiter.waitFor("0|com.cloud|7"))
        // One that alerted holds nothing back.
        limiter.onPosted(plainNote("done", silent = false))
        assertEquals(0L, limiter.waitFor("0|com.cloud|7"))
    }

    @Test
    fun `silent updates to a plain notification go at most every 2s with the latest delivered`() {
        var now = 20_000L
        val scheduled = mutableListOf<Pair<Runnable, Long>>()
        val delivered = mutableListOf<Notification>()
        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            silentWindowMs = 2_000L,
            nowMs = { now },
            schedule = { r, delayMs -> scheduled += r to delayMs },
            unschedule = { r -> scheduled.removeAll { it.first === r } },
            deliver = { delivered += it },
        )

        limiter.onPosted(plainNote("1 of 9", silent = true))
        assertEquals(1, delivered.size)
        now = 20_500L
        limiter.onPosted(plainNote("2 of 9", silent = true))
        now = 21_200L
        limiter.onPosted(plainNote("3 of 9", silent = true))
        assertEquals(1, delivered.size)
        assertEquals(1, scheduled.size)
        assertEquals(1_500L, scheduled.single().second)

        now = 22_000L
        scheduled.removeAt(0).first.run()
        assertEquals(listOf("1 of 9", "3 of 9"), delivered.map { it.text })
        assertEquals(0, limiter.pendingCountForTest())

        // Two seconds on, the next goes at once.
        now = 24_000L
        limiter.onPosted(plainNote("4 of 9", silent = true))
        assertEquals("4 of 9", delivered.last().text)
        assertTrue(scheduled.isEmpty())
    }

    @Test
    fun `an update that alerts goes at once and drops a waiting silent one`() {
        var now = 30_000L
        val scheduled = mutableListOf<Runnable>()
        val delivered = mutableListOf<Notification>()
        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            silentWindowMs = 2_000L,
            nowMs = { now },
            schedule = { r, _ -> scheduled += r },
            unschedule = { r -> scheduled.remove(r) },
            deliver = { delivered += it },
        )

        limiter.onPosted(plainNote("Uploading", silent = true))
        now = 30_300L
        limiter.onPosted(plainNote("Still uploading", silent = true))
        assertEquals(1, scheduled.size)

        now = 30_400L
        limiter.onPosted(plainNote("Upload failed", silent = false))
        assertEquals(listOf("Uploading", "Upload failed"), delivered.map { it.text })
        assertTrue(scheduled.isEmpty())
        assertEquals(0, limiter.pendingCountForTest())

        // Another key isn't held back by this one.
        limiter.onPosted(plainNote("Other", silent = true, key = "other"))
        assertEquals("Other", delivered.last().text)
    }

    @Test
    fun `rate limiter cancels pending timer on removal or clear leaving zero timers`() {
        var now = 10_000L
        val scheduled = mutableListOf<Runnable>()
        val delivered = mutableListOf<Notification>()

        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            nowMs = { now },
            schedule = { r, _ -> scheduled += r },
            unschedule = { r -> scheduled.remove(r) },
            deliver = { delivered += it },
        )

        limiter.onPosted(liveNote(key = "k1", progress = 10u))
        limiter.onPosted(liveNote(key = "k2", progress = 10u))
        now = 10_100L
        limiter.onPosted(liveNote(key = "k1", progress = 20u))
        limiter.onPosted(liveNote(key = "k2", progress = 30u))
        assertEquals(2, scheduled.size)

        limiter.cancel("k1")
        assertEquals(1, scheduled.size)
        assertEquals(1, limiter.pendingCountForTest())

        limiter.clear()
        assertTrue(scheduled.isEmpty())
        assertEquals(0, limiter.pendingCountForTest())
    }

    @Test
    fun `stale dequeued flush runnable cannot deliver a newer pending update or orphan its timer`() {
        var now = 10_000L
        val scheduled = mutableListOf<Pair<Runnable, Long>>()
        val delivered = mutableListOf<Notification>()

        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            nowMs = { now },
            schedule = { r, delayMs -> scheduled += r to delayMs },
            unschedule = { r -> scheduled.removeAll { it.first === r } },
            deliver = { delivered += it },
        )

        limiter.onPosted(liveNote(progress = 10u))
        now = 10_200L
        limiter.onPosted(liveNote(progress = 20u))
        // Simulate Main Looper having already dequeued task1 right before cancel/re-post runs.
        val task1 = scheduled.removeAt(0).first

        now = 10_300L
        limiter.cancel("0|com.ubercab|1")
        limiter.onPosted(liveNote(progress = 30u))
        now = 10_400L
        limiter.onPosted(liveNote(progress = 40u))
        assertEquals(2, delivered.size)
        assertEquals(1, scheduled.size)
        val task2 = scheduled.single().first

        // Stale task1 enters flush() after monitor release: must be ignored.
        task1.run()
        assertEquals(2, delivered.size)
        assertEquals(1, limiter.pendingCountForTest())

        // Only task2 flushes the newer pending update.
        now = 11_300L
        scheduled.removeAt(0).first.run()
        assertEquals(3, delivered.size)
        assertEquals(40u, delivered.last().live?.progress)
        assertEquals(0, limiter.pendingCountForTest())
        assertTrue(task1 !== task2)
    }

    @Test
    fun `switching from silent to live tightens an already scheduled flush delay`() {
        var now = 40_000L
        val scheduled = mutableListOf<Pair<Runnable, Long>>()
        val delivered = mutableListOf<Notification>()

        val limiter = LiveRateLimiter(
            windowMs = 1_000L,
            silentWindowMs = 2_000L,
            nowMs = { now },
            schedule = { r, delayMs -> scheduled += r to delayMs },
            unschedule = { r -> scheduled.removeAll { it.first === r } },
            deliver = { delivered += it },
        )

        val key = "0|com.cloud|9"
        limiter.onPosted(plainNote("Step 1", silent = true, key = key))
        now = 40_200L
        limiter.onPosted(plainNote("Step 2", silent = true, key = key))
        assertEquals(1, scheduled.size)
        assertEquals(1_800L, scheduled.single().second)
        val oldTask = scheduled.single().first

        now = 40_300L
        limiter.onPosted(liveNote(key = key, progress = 50u))
        assertEquals(1, scheduled.size)
        assertEquals(700L, scheduled.single().second)

        // Old dequeued task cannot flush early; new task delivers the live update.
        oldTask.run()
        assertEquals(1, delivered.size)
        now = 41_000L
        scheduled.removeAt(0).first.run()
        assertEquals(2, delivered.size)
        assertEquals(50u, delivered.last().live?.progress)
    }

    @Test
    fun `buildLive extracts progress, segments, points, chip and chronometer`() {
        // Non-live notification returns null.
        assertNull(
            NotificationReader.buildLive(
                progress = 0,
                progressMax = 0,
                indeterminate = false,
                chip = null,
                segments = emptyList(),
                points = emptyList(),
                chronometer = false,
                countdown = false,
                promoted = false,
            ),
        )

        // Segmented ProgressStyle computes max from segments if progressMax is 0, clamps progress & chip.
        val segmented = NotificationReader.buildLive(
            progress = 75,
            progressMax = 0,
            indeterminate = false,
            chip = "  7 mins away from stop  ",
            segments = listOf(
                LiveSegment(length = 30u, color = 0xFF4CAF50u),
                LiveSegment(length = 70u, color = null),
            ),
            points = listOf(
                LivePoint(position = 30u, color = null),
                LivePoint(position = 250u, color = null), // out of range, filtered
            ),
            chronometer = true,
            countdown = true,
            promoted = true,
        )
        assertNotNull(segmented)
        assertEquals(75u, segmented!!.progress)
        assertEquals(100u, segmented.max)
        assertFalse(segmented.indeterminate)
        assertEquals(16, segmented.chip?.length)
        assertEquals(2, segmented.segments.size)
        assertEquals(1, segmented.points.size)
        assertTrue(segmented.chronometer)
        assertTrue(segmented.countdown)
    }

    @Test
    fun `task notifications format duration and completion strings`() {
        assertEquals("Took 38s", TaskNotifications.formatTook(38_100L))
        assertEquals("Took 4m 12s", TaskNotifications.formatTook(252_000L))
        assertEquals("Took 1h 04m", TaskNotifications.formatTook(3_840_000L))

        assertEquals("cargo test finished", TaskNotifications.completionTitle("cargo test", 0))
        assertEquals("cargo build failed (exit 101)", TaskNotifications.completionTitle("cargo build", 101))
        assertEquals("Took 4m 12s · My-PC", TaskNotifications.completionBody("My-PC", 252_000L))
        assertEquals("cargo…", TaskNotifications.shortChipText("cargo build --release"))
    }

    @Test
    fun `canSenderReadUri prevents confused-deputy URI access from notifications`() {
        // Reject file:// URIs unconditionally.
        assertFalse(
            NotificationReader.canSenderReadUri(
                scheme = "file",
                authority = null,
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = null,
                providerExported = false,
                providerReadPerm = null,
                hasExplicitUriGrant = false,
                holdsReadPerm = false,
                holdsMediaPerm = false,
            ),
        )
        // Reject NectarLink's own FileProvider even if an explicit URI grant were somehow claimed.
        assertFalse(
            NotificationReader.canSenderReadUri(
                scheme = "content",
                authority = "app.nectarlink.files",
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = 10100,
                providerExported = false,
                providerReadPerm = null,
                hasExplicitUriGrant = true,
                holdsReadPerm = true,
                holdsMediaPerm = true,
            ),
        )
        // Allow when the posting app owns the ContentProvider (e.g. chat app attachment).
        assertTrue(
            NotificationReader.canSenderReadUri(
                scheme = "content",
                authority = "com.whatsapp.provider.media",
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = 10200,
                providerExported = false,
                providerReadPerm = null,
                hasExplicitUriGrant = false,
                holdsReadPerm = false,
                holdsMediaPerm = false,
            ),
        )
        // Reject MediaStore URI when posting app has neither an explicit URI grant nor media permission.
        assertFalse(
            NotificationReader.canSenderReadUri(
                scheme = "content",
                authority = "media",
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = 10050,
                providerExported = true,
                providerReadPerm = null,
                hasExplicitUriGrant = false,
                holdsReadPerm = false,
                holdsMediaPerm = false,
            ),
        )
        // Allow MediaStore URI when posting app holds media permission.
        assertTrue(
            NotificationReader.canSenderReadUri(
                scheme = "content",
                authority = "media",
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = 10050,
                providerExported = true,
                providerReadPerm = null,
                hasExplicitUriGrant = false,
                holdsReadPerm = false,
                holdsMediaPerm = true,
            ),
        )
        // Strip user-id authority prefixes so 0@app.nectarlink.files and 0@sms cannot bypass blocked checks.
        for (prefixed in listOf("0@app.nectarlink.files", "0@sms")) {
            assertFalse(
                NotificationReader.canSenderReadUri(
                    scheme = "content",
                    authority = prefixed,
                    appPackage = "app.nectarlink",
                    appUid = 10100,
                    postingUid = 10200,
                    providerUid = 10050,
                    providerExported = true,
                    providerReadPerm = null,
                    hasExplicitUriGrant = true,
                    holdsReadPerm = true,
                    holdsMediaPerm = false,
                ),
            )
        }
        // Without an explicit URI grant, 0@media must hit the media permission gate rather than falling through.
        assertFalse(
            NotificationReader.canSenderReadUri(
                scheme = "content",
                authority = "0@media",
                appPackage = "app.nectarlink",
                appUid = 10100,
                postingUid = 10200,
                providerUid = 10050,
                providerExported = true,
                providerReadPerm = "android.permission.READ_EXTERNAL_STORAGE",
                hasExplicitUriGrant = false,
                holdsReadPerm = true,
                holdsMediaPerm = false,
            ),
        )
    }

    @Test
    fun `notificationWhenMs prefers notification when over later re-enqueue postTime`() {
        assertEquals(21_040L, NotificationReader.notificationWhenMs(notificationWhen = 21_040L, postTime = 23_360L))
        assertEquals(23_360L, NotificationReader.notificationWhenMs(notificationWhen = 0L, postTime = 23_360L))
        assertEquals(23_360L, NotificationReader.notificationWhenMs(notificationWhen = -1L, postTime = 23_360L))
    }

    @Test
    fun `notificationWhenMs ignores an app time in the future except for a chronometer`() {
        val post = 1_000_000L
        // A reminder that names an event tomorrow sorts by when it was posted.
        assertEquals(post, NotificationReader.notificationWhenMs(post + 86_400_000L, post))
        // A few seconds of clock skew still counts as the app's time.
        assertEquals(post + 5_000L, NotificationReader.notificationWhenMs(post + 5_000L, post))
        // A countdown's end time is kept: the PC shows the timer from it.
        assertEquals(post + 600_000L, NotificationReader.notificationWhenMs(post + 600_000L, post, chronometer = true))
    }

    @Test
    fun `the same pixels in a new bitmap are known again and other pixels are not`() {
        val picture = ByteArray(64 * 64 * 4) { (it % 251).toByte() }
        val again = picture.copyOf()
        val other = picture.copyOf().also { it[1_000] = (it[1_000] + 1).toByte() }
        assertEquals(NotificationReader.pixelsHash(picture), NotificationReader.pixelsHash(again))
        assertFalse(NotificationReader.pixelsHash(picture) == NotificationReader.pixelsHash(other))
        assertEquals(16, NotificationReader.pixelsHash(picture).length)
    }
}
