// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.Manifest
import android.app.AlarmManager
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import android.media.AudioAttributes
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowAlarmManager

/** The reminders of Desk clock tasks (#1470) with Android's alarms and notifications. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class TaskRemindersTest {
    private val app get() = RuntimeEnvironment.getApplication()
    private val store get() = DeskTaskStore.get(app)
    private val alarms get() = app.getSystemService(AlarmManager::class.java)
    private val notifications get() = app.getSystemService(NotificationManager::class.java)
    private val soon: LocalDateTime = LocalDateTime.now().plusHours(2).truncatedTo(ChronoUnit.MINUTES)

    private fun ms(at: LocalDateTime) = at.atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()

    private fun set() = shadowOf(alarms).scheduledAlarms

    private fun receive(intent: Intent) = TaskReminderReceiver().onReceive(app, intent)

    @Before
    fun start() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        ShadowAlarmManager.setCanScheduleExactAlarms(true)
        DeskTaskStore.forget()
    }

    @After
    fun stop() = DeskTaskStore.forget()

    @Test
    fun oneAlarmIsSetForTheNextTimeAndGoesWithIt() {
        store.add("no time")
        assertTrue(set().isEmpty())
        store.add("later", soon.plusHours(1))
        store.add("soon", soon)
        assertEquals(listOf(ms(soon)), set().map { it.triggerAtMs })
        store.clear()
        assertTrue(set().isEmpty())
    }

    @Test
    fun withoutThePermissionTheTwoStandInsAreSet() {
        ShadowAlarmManager.setCanScheduleExactAlarms(false)
        store.add("soon", soon)
        assertEquals(listOf(ms(soon), ms(soon)), set().map { it.triggerAtMs })
        assertFalse(TaskReminders.exact(app))
        // Only a build that may ask leads to Android's page.
        assertEquals(BuildConfig.PLAY, TaskReminders.exactSettings(app) == null)
    }

    @Test
    fun aRestartAnUpdateAndANewClockSetTheAlarmAgain() {
        store.add("soon", soon)
        for (action in listOf(
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            Intent.ACTION_TIME_CHANGED,
            Intent.ACTION_TIMEZONE_CHANGED,
            AlarmManager.ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED,
        )) {
            alarms.cancel(TaskReminderReceiver.due(app))
            assertTrue(set().isEmpty())
            receive(Intent(action))
            assertEquals(action, listOf(ms(soon)), set().map { it.triggerAtMs })
        }
    }

    @Test
    fun aMissedOneShowsAfterEachRestartUntilItIsAnswered() {
        store.add("missed", LocalDateTime.now().minusHours(3), ring = true)
        receive(Intent(Intent.ACTION_BOOT_COMPLETED))
        val shown = shadowOf(notifications).allNotifications.single()
        assertEquals(0, shown.flags and Notification.FLAG_INSISTENT)
        notifications.cancelAll()
        receive(Intent(Intent.ACTION_BOOT_COMPLETED))
        assertEquals(1, shadowOf(notifications).allNotifications.size)
        receive(Intent(TaskReminderReceiver.ACTION_STOP).setData(TaskReminderReceiver.data(store.tasks.value.single().id)))
        notifications.cancelAll()
        receive(Intent(Intent.ACTION_BOOT_COMPLETED))
        assertTrue(shadowOf(notifications).allNotifications.isEmpty())
    }

    @Test
    fun theButtonsAnswerIt() {
        store.add("one", LocalDateTime.now().minusMinutes(1))
        val id = store.tasks.value.single().id
        receive(Intent(TaskReminderReceiver.ACTION_DUE))
        assertTrue(store.tasks.value.single().alerting)
        receive(Intent(TaskReminderReceiver.ACTION_SNOOZE).setData(TaskReminderReceiver.data(id)))
        assertNotNull(store.tasks.value.single().snoozedUntil)
        assertFalse(store.tasks.value.single().alerting)
        receive(Intent(TaskReminderReceiver.ACTION_DONE).setData(TaskReminderReceiver.data(id)))
        assertTrue(store.tasks.value.single().done)
        assertNull(store.tasks.value.single().snoozedUntil)
    }

    private fun build(rings: Boolean, id: String = "a"): Notification {
        val task = DeskTask(id, "Therapy", due = soon, ring = rings, alerting = true, ringingSince = if (rings) 1L else null)
        return TaskReminderNotifications.build(app, task, rings = rings, late = false, silent = false)
    }

    @Test
    fun aPlainReminderSoundsOnceAndARingingOneUntilItIsAnswered() {
        val plain = build(rings = false)
        assertEquals(0, plain.flags and Notification.FLAG_INSISTENT)
        assertNull(plain.fullScreenIntent)
        assertEquals(2, plain.actions.size)
        val ringing = build(rings = true)
        assertTrue(ringing.flags and Notification.FLAG_INSISTENT != 0)
        assertEquals(Notification.CATEGORY_ALARM, ringing.category)
        assertEquals(app.getString(R.string.action_stop), ringing.actions.first().title)
        // Play keeps full-screen notifications to calling and alarm apps.
        assertEquals(!BuildConfig.PLAY, ringing.fullScreenIntent != null)
    }

    @Test
    fun oneThatComesWhileAnotherShowsIsNotMutedInItsGroup() {
        val groups = listOf("a", "b").map { build(rings = true, id = it).group }
        assertEquals(2, groups.filterNotNull().distinct().size)
    }

    @Test
    fun theLockScreenDoesNotSayWhatItIsAndRingingIsAnAlarmToDoNotDisturb() {
        val notification = build(rings = true)
        assertEquals(Notification.VISIBILITY_PRIVATE, notification.visibility)
        val shown = notification.publicVersion.extras
        assertFalse(shown.toString().contains("Therapy"))
        assertEquals(app.getString(R.string.desk_task_reminder), shown.getCharSequence(Notification.EXTRA_TITLE).toString())
        store.add("ring", LocalDateTime.now().minusMinutes(1), ring = true)
        receive(Intent(TaskReminderReceiver.ACTION_DUE))
        val channel = notifications.getNotificationChannel(notification.channelId)
        assertEquals(AudioAttributes.USAGE_ALARM, channel.audioAttributes.usage)
        assertEquals(NotificationManager.IMPORTANCE_HIGH, channel.importance)
    }
}
