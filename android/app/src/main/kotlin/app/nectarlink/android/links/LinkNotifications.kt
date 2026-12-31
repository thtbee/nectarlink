// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.links

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.core.net.toUri
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.core.ClipKind
import app.nectarlink.core.ClipSuggestion
import app.nectarlink.core.mapsWebUrl
import app.nectarlink.core.trackingSearchUrl

/**
 * Links and smart clipboard actions from a PC: Android doesn't let an app in
 * the background open screens, so links and background clip suggestions wait
 * in a notification on the same channel.
 */
object LinkNotifications {
    /** Also Play on phone's offers ([app.nectarlink.android.media.WatchOffers]). */
    internal const val CHANNEL = "links"
    private const val TAG = "link"
    private const val CLIP_TAG = "clip_suggestion"
    private const val CLIP_NOTIFICATION_ID = 0x434C4950 // "CLIP"
    private const val CLIP_LARGE_TAG = "clip_image_too_large"
    private const val CLIP_LARGE_NOTIFICATION_ID = 0x434C4951

    fun createChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_links), NotificationManager.IMPORTANCE_HIGH),
        )
    }

    /**
     * Shows a link, video with timestamp, or map location from a PC: opened right away
     * while NectarLink is in front, otherwise as a notification to tap (never opened over
     * whatever the user is doing). False if it could do neither.
     */
    fun show(context: Context, pcName: String, url: String): Boolean {
        val handoff = app.nectarlink.core.extractHandoffLink(url)
        val viewIntent = if (url.startsWith("geo:", ignoreCase = true)) {
            val geoIntent = Intent(Intent.ACTION_VIEW, url.toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (geoIntent.resolveActivity(context.packageManager) != null) {
                geoIntent
            } else {
                val webFallback = app.nectarlink.core.geoToMapsHttps(url) ?: url
                Intent(Intent.ACTION_VIEW, webFallback.toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
        } else {
            Intent(Intent.ACTION_VIEW, url.toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        if (appInForeground() && runCatching { context.startActivity(viewIntent) }.isSuccess) return true
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }

        val open = runCatching {
            PendingIntent.getActivity(
                context,
                url.hashCode(),
                viewIntent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }.getOrNull() ?: return false
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val title = when (handoff?.kind) {
            app.nectarlink.core.HandoffKind.MAP_LOCATION -> context.getString(R.string.handoff_map_from, from)
            app.nectarlink.core.HandoffKind.VIDEO_LINK -> context.getString(R.string.handoff_video_from, from)
            else -> context.getString(R.string.link_from, from)
        }
        val shown = handoff?.label ?: url.substringAfter("://").removeSuffix("/")
        val actionLabel = when (handoff?.kind) {
            app.nectarlink.core.HandoffKind.MAP_LOCATION -> context.getString(R.string.clip_action_maps)
            app.nectarlink.core.HandoffKind.VIDEO_LINK -> context.getString(R.string.handoff_action_continue_video)
            else -> context.getString(R.string.clip_action_open)
        }
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(shown)
            .setStyle(NotificationCompat.BigTextStyle().bigText(shown))
            .setContentIntent(open)
            .addAction(0, actionLabel, open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setGroup(ownGroup(TAG, url.hashCode().toString()))
            .build()
        return runCatching {
            createChannel(context)
            NotificationManagerCompat.from(context).notify(TAG, url.hashCode(), notification)
        }.isSuccess
    }

    private fun appInForeground(): Boolean =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    /** Short action chip label for a [ClipKind]. */
    fun actionLabel(context: Context, kind: ClipKind): String = when (kind) {
        ClipKind.WEB_LINK -> context.getString(R.string.clip_action_open)
        ClipKind.STREET_ADDRESS -> context.getString(R.string.clip_action_maps)
        ClipKind.PHONE_NUMBER -> context.getString(R.string.clip_action_call)
        ClipKind.TRACKING_NUMBER -> context.getString(R.string.clip_action_track)
        ClipKind.EMAIL -> context.getString(R.string.clip_action_email)
    }

    /** Builds the Android [Intent] for a [ClipSuggestion]. */
    fun intentForSuggestion(context: Context, suggestion: ClipSuggestion): Intent = when (suggestion.kind) {
        ClipKind.WEB_LINK -> Intent(Intent.ACTION_VIEW, suggestion.target.toUri())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ClipKind.STREET_ADDRESS -> {
            val geoIntent = Intent(
                Intent.ACTION_VIEW,
                Uri.parse("geo:0,0?q=${Uri.encode(suggestion.target)}"),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (geoIntent.resolveActivity(context.packageManager) != null) {
                geoIntent
            } else {
                Intent(Intent.ACTION_VIEW, mapsWebUrl(suggestion.target).toUri())
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
        }
        ClipKind.PHONE_NUMBER -> Intent(
            Intent.ACTION_DIAL,
            Uri.fromParts("tel", suggestion.target, null),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ClipKind.TRACKING_NUMBER -> Intent(
            Intent.ACTION_VIEW,
            trackingSearchUrl(suggestion.target).toUri(),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ClipKind.EMAIL -> Intent(
            Intent.ACTION_SENDTO,
            Uri.fromParts("mailto", suggestion.target, null),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }

    /** Runs a [ClipSuggestion] action on this phone, with web/view fallback if needed. */
    fun runSuggestion(context: Context, suggestion: ClipSuggestion) {
        dismissClipSuggestion(context)
        val primary = intentForSuggestion(context, suggestion)
        if (runCatching { context.startActivity(primary) }.isSuccess) return
        val fallback = when (suggestion.kind) {
            ClipKind.STREET_ADDRESS -> Intent(Intent.ACTION_VIEW, mapsWebUrl(suggestion.target).toUri())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            ClipKind.EMAIL -> Intent(Intent.ACTION_VIEW, Uri.fromParts("mailto", suggestion.target, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            else -> null
        }
        if (fallback != null) {
            runCatching { context.startActivity(fallback) }
        }
    }

    /**
     * Builds and posts a clip suggestion notification, returning false if Android returns a
     * null [PendingIntent] or any platform call throws (#1116).
     */
    internal fun <I, P, N> postClipSuggestionSafely(
        buildIntent: () -> I,
        buildPendingIntent: (I) -> P?,
        buildNotification: (P) -> N,
        notify: (N) -> Unit,
    ): Boolean = runCatching {
        val intent = buildIntent()
        val pending = buildPendingIntent(intent) ?: return false
        val notification = buildNotification(pending)
        notify(notification)
    }.isSuccess

    /** Shows a silent notification with the suggested action chip for a received clip. */
    fun showClipSuggestion(context: Context, pcName: String, suggestion: ClipSuggestion): Boolean {
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val label = actionLabel(context, suggestion.kind)
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        return postClipSuggestionSafely(
            buildIntent = { intentForSuggestion(context, suggestion) },
            buildPendingIntent = { intent ->
                PendingIntent.getActivity(
                    context,
                    CLIP_NOTIFICATION_ID,
                    intent,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
            },
            buildNotification = { pending ->
                NotificationCompat.Builder(context, CHANNEL)
                    .setSmallIcon(R.drawable.ic_notification)
                    .setContentTitle(context.getString(R.string.clip_received_from, from))
                    .setContentText(label)
                    .setContentIntent(pending)
                    .addAction(0, label, pending)
                    .setSilent(true)
                    .setAutoCancel(true)
                    .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
                    .setPriority(NotificationCompat.PRIORITY_DEFAULT)
                    .build()
            },
            notify = { notification ->
                createChannel(context)
                NotificationManagerCompat.from(context).notify(CLIP_TAG, CLIP_NOTIFICATION_ID, notification)
            },
        )
    }

    fun dismissClipSuggestion(context: Context) {
        runCatching { NotificationManagerCompat.from(context).cancel(CLIP_TAG, CLIP_NOTIFICATION_ID) }
    }

    /**
     * Shows a silent background notification when a copied image is skipped for exceeding
     * the automatic background sync cap (#1499). Returns false when the app is in front
     * (caller shows an in-app snackbar instead) or notification permission isn't granted.
     */
    fun showClipImageTooLarge(context: Context, maxMiB: Int): Boolean {
        if (appInForeground()) return false
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val title = context.getString(R.string.clip_auto_image_too_large_title)
        val body = context.getString(R.string.clip_auto_image_too_large, maxMiB)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setSilent(true)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .build()
        return runCatching {
            createChannel(context)
            NotificationManagerCompat.from(context).notify(CLIP_LARGE_TAG, CLIP_LARGE_NOTIFICATION_ID, notification)
        }.isSuccess
    }
}

