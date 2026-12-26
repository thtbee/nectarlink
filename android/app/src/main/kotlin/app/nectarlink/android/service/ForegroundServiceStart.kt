// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.annotation.StringRes
import androidx.core.content.ContextCompat

/**
 * Starts a service that promotes itself to the foreground via `startForeground()`,
 * preferring [Context.startService] so Android does not arm the 5-to-10-second
 * `ForegroundServiceDidNotStartInTimeException` timer when the app is in the
 * foreground, already holds a foreground service, or is exempt from battery
 * optimization (#1111, #1350, #1364).
 *
 * Falls back to [ContextCompat.startForegroundService] only when Android refuses
 * the plain start with [IllegalStateException] and [allowForegroundFallback] is
 * true. Marks the intent with [EXTRA_FOREGROUND_START] on that path so the
 * service knows it must promote before stopping.
 */
internal object ForegroundServiceStart {
    internal const val EXTRA_FOREGROUND_START = "app.nectarlink.extra.FOREGROUND_START"

    // Camera and microphone promotion can be denied even after launch. Never
    // arm the foreground deadline for these services, including control intents.
    fun capture(context: Context, intent: Intent): Result<ConnectionService.StartStrategy> =
        start(context, intent, allowForegroundFallback = false)

    /** Says [what] couldn't start. */
    fun showRetry(context: Context, @StringRes what: Int) {
        Toast.makeText(context, what, Toast.LENGTH_SHORT).show()
    }

    internal fun start(
        context: Context,
        intent: Intent,
        allowForegroundFallback: Boolean = true,
    ): Result<ConnectionService.StartStrategy> = start(
        plain = { context.startService(intent) },
        foreground = {
            intent.putExtra(EXTRA_FOREGROUND_START, true)
            ContextCompat.startForegroundService(context, intent)
        },
        allowForegroundFallback = allowForegroundFallback,
    )

    internal fun start(
        plain: () -> Unit,
        foreground: () -> Unit,
        allowForegroundFallback: Boolean = true,
    ): Result<ConnectionService.StartStrategy> {
        val refused = try {
            plain()
            return Result.success(ConnectionService.StartStrategy.START_SERVICE)
        } catch (e: IllegalStateException) {
            e
        } catch (e: RuntimeException) {
            return Result.failure(e)
        }
        if (!allowForegroundFallback) return Result.failure(refused)
        return runCatching {
            foreground()
            ConnectionService.StartStrategy.START_FOREGROUND_SERVICE
        }
    }
}
