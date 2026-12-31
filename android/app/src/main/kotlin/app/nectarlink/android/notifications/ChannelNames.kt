// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.NotificationManager
import android.content.Context
import app.nectarlink.android.R

/**
 * The notification channels' names, so they can follow a change of language: Android keeps the
 * name a channel was made with, and most are made only when their feature first shows something.
 */
internal object ChannelNames {
    val names: Map<String, Int> = mapOf(
        "app_calls" to R.string.app_call_channel,
        "banking_pause" to R.string.banking_channel,
        "call_audio_on_pc" to R.string.channel_call_audio,
        "chat" to R.string.channel_chat,
        "connection" to R.string.channel_connection,
        "continuity_camera_requests" to R.string.channel_camera_requests,
        "desk_task_reminders" to R.string.channel_desk_tasks,
        "desk_task_ringing" to R.string.channel_desk_tasks_ringing,
        "device_control" to R.string.channel_device_control,
        "elevated_pairing" to R.string.channel_elevated,
        "links" to R.string.channel_links,
        "mic" to R.string.channel_mic,
        "mic_requests" to R.string.channel_mic_requests,
        "mirror_requests" to R.string.channel_mirror_requests,
        "mirroring" to R.string.channel_mirroring,
        "pc_battery" to R.string.channel_pc_battery,
        "pc_media" to R.string.channel_pc_media,
        "pc_notifications" to R.string.channel_pc_notifications,
        "pc_tasks" to R.string.channel_pc_tasks,
        "pc_tasks_running" to R.string.channel_pc_tasks_running,
        "peer_notifications" to R.string.channel_peer_notifications,
        "permission_asks" to R.string.channel_permission_asks,
        "phone_battery_limits" to R.string.channel_battery_limits,
        "phone_screen" to R.string.channel_phone_screen,
        "phone_screen_asks" to R.string.channel_phone_screen_asks,
        "phone_screen_seen" to R.string.channel_phone_screen_seen,
        "project" to R.string.star_channel,
        "proximity_asks" to R.string.channel_proximity_asks,
        "proximity_requests" to R.string.channel_proximity_requests,
        "received" to R.string.channel_received,
        "recorder" to R.string.channel_recorder,
        "report_replies" to R.string.channel_report_replies,
        "report_requests" to R.string.channel_report_requests,
        "ringing" to R.string.channel_ringing,
        "ringing_alarm" to R.string.channel_ringing,
        "screen_seen" to R.string.channel_screen_seen,
        "transfers" to R.string.channel_transfers,
        "unlock_requests" to R.string.channel_unlock_requests,
        "webcam" to R.string.channel_webcam,
        "webcam_requests" to R.string.channel_webcam_requests,
        "wifi_share" to R.string.channel_wifi_share,
    )

    /** Names the channels there are in the language in use. What the user set on them stays. */
    fun refresh(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        for (channel in manager.notificationChannels) {
            val name = context.getString(names[channel.id.substringBefore(':')] ?: continue)
            if (channel.name?.toString() == name) continue
            channel.name = name
            manager.createNotificationChannel(channel)
        }
    }
}
