// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import android.os.SystemClock
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.ui.settings.findActivity
import app.nectarlink.android.ui.settings.openAppInfoSettings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * Android's prompts asked from the app's root ([PermissionPromptHost]), for
 * what may come after a disclosure ([Disclosures]): the screen that asked can
 * be gone by the time the user continues (it went dark at sunset, a
 * notification was tapped), and its own launcher with it. So what waits is the
 * list of permissions, not a launcher.
 */
internal object PermissionPrompts {
    private val _asking = MutableStateFlow<List<String>?>(null)
    val asking: StateFlow<List<String>?> = _asking.asStateFlow()

    private val _answers = MutableStateFlow(0)
    /** Goes up with each answer, for a screen that shows whether it has access. */
    val answers: StateFlow<Int> = _answers.asStateFlow()

    fun ask(permissions: Array<String>) {
        if (permissions.isNotEmpty()) _asking.value = permissions.toList()
    }

    fun taken(permissions: List<String>) {
        _asking.compareAndSet(permissions, null)
    }

    fun answered() = _answers.update { it + 1 }

    /**
     * Whether Android said no by itself, without showing its prompt: it does
     * after two refusals. An app isn't told, but nobody answers a prompt in
     * [UNSHOWN_MS]; and where a reason could still be shown ([rationale]), Android
     * would ask again. A no the user just gave is left at that.
     */
    fun wasNotShown(grants: Map<String, Boolean>, tookMs: Long, rationale: (String) -> Boolean): Boolean =
        grants.isNotEmpty() && grants.values.none { it } && tookMs in 0 until UNSHOWN_MS && grants.keys.none(rationale)

    /** Says that Android won't ask, and opens the app's page in its settings, where the permission is. */
    fun openSettings(context: Context) {
        Toast.makeText(context.applicationContext, R.string.permission_in_settings, Toast.LENGTH_LONG).show()
        openAppInfoSettings(context)
    }

    const val UNSHOWN_MS = 300L
}

/** Asks for [permissions] after their disclosure (Google Play build), from the app's root. */
internal fun askDisclosed(context: Context, permissions: Array<String>) =
    Disclosures.beforePermissions(context, permissions) { PermissionPrompts.ask(it) }

/** Asks for [permissions] from a card about [kind]: at once when the card says the disclosure itself, else after it. */
internal fun askFromCard(context: Context, kind: Disclosures.Kind, permissions: Array<String>) =
    if (Disclosures.onCard(kind, permissions)) PermissionPrompts.ask(permissions) else askDisclosed(context, permissions)

/** Shows the prompts [PermissionPrompts] is asked for. Once, at the app's root. */
@Composable
internal fun PermissionPromptHost(onAnswer: () -> Unit) {
    val request = rememberPermissionRequest {
        PermissionPrompts.answered()
        onAnswer()
    }
    val asking by PermissionPrompts.asking.collectAsState()
    LaunchedEffect(asking) {
        asking?.let {
            PermissionPrompts.taken(it)
            request.ask(*it.toTypedArray())
        }
    }
}

/**
 * Asks once for the place photos were taken, for people who allowed Photos before that was
 * asked for with it ([RecentPhotos.placeToAsk]). Android shows no question for it; the Google
 * Play build says what it's for first. Waits until nothing else is asked ([free]).
 */
@Composable
internal fun PhotoPlaceRequest(free: Boolean, onAnswer: () -> Unit) {
    val context = LocalContext.current
    var asked by rememberSaveable { mutableStateOf(false) }
    val request = rememberPermissionRequest { grants ->
        // Empty when another question was still open: next time, then.
        if (grants.isNotEmpty()) RecentPhotos.placeAsked(context)
        PermissionPrompts.answered()
        onAnswer()
    }
    LaunchedEffect(free) {
        if (!free || asked) return@LaunchedEffect
        val place = RecentPhotos.placeToAsk(context)
        if (place.isEmpty()) return@LaunchedEffect
        asked = true
        // Its disclosure isn't shown at every start to someone who said Not now.
        if (BuildConfig.PLAY) RecentPhotos.placeAsked(context)
        Disclosures.beforePermissions(context, place) { request.askQuietly(*it) }
    }
}

/** Asks Android for permissions, see [rememberPermissionRequest]. */
internal class PermissionRequest(private val launch: (permissions: Array<String>, tapped: Boolean) -> Unit) {
    /** The user tapped for it: when Android doesn't show its prompt any more, its settings open instead. */
    fun ask(vararg permissions: String) = launch(arrayOf(*permissions), true)

    /** A screen asks as it opens: with no prompt nothing happens, and its button can still be tapped. */
    fun askQuietly(vararg permissions: String) = launch(arrayOf(*permissions), false)
}

/**
 * A permission request whose button never does nothing: once Android stopped
 * asking, it opens the app's page in Android's settings
 * ([PermissionPrompts.wasNotShown]). [onAnswer] gets what was granted.
 */
@Composable
internal fun rememberPermissionRequest(onAnswer: (Map<String, Boolean>) -> Unit): PermissionRequest {
    val context = LocalContext.current
    var askedAt by rememberSaveable { mutableLongStateOf(0L) }
    var tapped by rememberSaveable { mutableStateOf(false) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
        onAnswer(grants)
        val unshown = PermissionPrompts.wasNotShown(grants, SystemClock.elapsedRealtime() - askedAt) {
            context.findActivity()?.shouldShowRequestPermissionRationale(it) == true
        }
        if (tapped && unshown) PermissionPrompts.openSettings(context)
    }
    return remember(launcher) {
        PermissionRequest { permissions, byTap ->
            askedAt = SystemClock.elapsedRealtime()
            tapped = byTap
            launcher.launch(permissions)
        }
    }
}
