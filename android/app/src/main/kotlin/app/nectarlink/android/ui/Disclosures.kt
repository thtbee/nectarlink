// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import androidx.activity.result.ActivityResultLauncher
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * What NectarLink does with personal data, said in the app before Android's
 * own prompt or settings page for it, with Continue and Not now (Google Play's
 * prominent disclosure, .private Play plan section 4).
 *
 * Only in the Google Play build; the GitHub and F-Droid builds go straight to
 * Android's prompt, as each feature's own screen already says what it's for.
 *
 * A disclosure shows until what it's for is granted: Continue isn't remembered
 * on its own, so backing out of Android's prompt or page shows it again next
 * time. The apps list is remembered on Continue, Elevated when setup starts.
 */
object Disclosures {
    enum class Kind(
        @StringRes val title: Int,
        @StringRes val text: Int,
        /** Says the data goes to paired PCs (adds the end-to-end line under it). */
        val sharedWithPcs: Boolean = true,
        /** Shown on its own, never in one dialog with another kind. */
        val alone: Boolean = false,
        /** Has a consent stored by NectarLink. */
        val remembered: Boolean = false,
    ) {
        Messages(R.string.disclosure_messages_title, R.string.disclosure_messages_text),
        Calls(R.string.disclosure_calls_title, R.string.disclosure_calls_text),
        Contacts(R.string.disclosure_contacts_title, R.string.disclosure_contacts_text),
        Photos(R.string.disclosure_photos_title, R.string.disclosure_photos_text),
        Notifications(R.string.disclosure_notifications_title, R.string.disclosure_notifications_text),
        Apps(R.string.disclosure_apps_title, R.string.disclosure_apps_text, remembered = true),
        Control(R.string.disclosure_control_title, R.string.disclosure_control_text, sharedWithPcs = false, alone = true),
        Elevated(R.string.elevated_title, R.string.disclosure_elevated_text, sharedWithPcs = false, alone = true, remembered = true),
        UsageAccess(R.string.disclosure_usage_title, R.string.disclosure_usage_text, sharedWithPcs = false, alone = true),
    }

    /** Kinds waiting for an answer, together in one dialog, and what runs on Continue. */
    class Ask(val kinds: List<Kind>, val declined: () -> Unit = {}, val then: () -> Unit)

    private const val PREFS = "disclosures"
    private val _asking = MutableStateFlow<Ask?>(null)
    val asking: StateFlow<Ask?> = _asking.asStateFlow()

    private val _remembered = MutableStateFlow<Set<Kind>?>(null)

    /**
     * Runs [then] once the user has read and continued past each of [kinds] that
     * isn't granted yet (at once, when there's none, and always outside Play).
     * Kinds shown [Kind.alone] come one dialog at a time.
     */
    fun before(context: Context, vararg kinds: Kind, then: () -> Unit) {
        if (!BuildConfig.PLAY) return then()
        val app = context.applicationContext
        val due = kinds.distinct().filterNot { granted(app, it) }
        ask(groups(due), then)
    }

    /** [before], for the kinds Android's runtime [permissions] are about (those not granted yet). */
    fun beforePermissions(context: Context, permissions: Array<String>, then: (Array<String>) -> Unit) {
        if (!BuildConfig.PLAY) return then(permissions)
        val app = context.applicationContext
        val missing = permissions.filter { ContextCompat.checkSelfPermission(app, it) != PackageManager.PERMISSION_GRANTED }
        val due = kindsOf(missing.toTypedArray())
        val primary = due - Kind.Contacts
        ask(groups(primary)) {
            if (Kind.Contacts !in due) {
                then(permissions)
            } else {
                _asking.value = Ask(listOf(Kind.Contacts), declined = {
                    if (primary.isNotEmpty()) then(withoutContacts(permissions))
                }) { then(permissions) }
            }
        }
    }

    internal fun withoutContacts(permissions: Array<String>) =
        permissions.filterNot { it == Manifest.permission.READ_CONTACTS }.toTypedArray()

    /** Whether the user continued past [kind] (only [Kind.remembered] ones are kept). Always outside Play. */
    fun accepted(context: Context, kind: Kind): Boolean = !BuildConfig.PLAY || remembered(context.applicationContext, kind)

    /** Whether paired PCs may get the installed apps list: outside Play always; on Play once allowed. */
    fun appsShared(context: Context): Boolean = accepted(context, Kind.Apps)

    /** The [Kind.remembered] kinds continued past, to show in the UI (loaded on first call). */
    fun rememberedKinds(context: Context): StateFlow<Set<Kind>?> {
        load(context.applicationContext)
        return _remembered.asStateFlow()
    }

    /** Stops sharing the installed apps list, until the user allows it again (Play). */
    fun stopSharingApps(context: Context) = forget(context.applicationContext, Kind.Apps)

    fun startingElevated(context: Context) {
        if (BuildConfig.PLAY) remember(context.applicationContext, Kind.Elevated)
    }

    fun forgetElevated(context: Context) {
        if (BuildConfig.PLAY) forget(context.applicationContext, Kind.Elevated)
    }

    /** Asks before the installed apps list goes to paired PCs, then runs [then]. */
    fun shareApps(context: Context, then: () -> Unit = {}) = before(context, Kind.Apps, then = then)

    internal fun kindsOf(permissions: Array<String>): List<Kind> = permissions.mapNotNull { permission ->
        when (permission) {
            Manifest.permission.READ_SMS, Manifest.permission.SEND_SMS, Manifest.permission.RECEIVE_SMS -> Kind.Messages
            Manifest.permission.READ_CALL_LOG, Manifest.permission.READ_PHONE_STATE,
            Manifest.permission.CALL_PHONE, Manifest.permission.ANSWER_PHONE_CALLS,
            Manifest.permission.READ_PHONE_NUMBERS -> Kind.Calls
            Manifest.permission.READ_CONTACTS -> Kind.Contacts
            Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO,
            Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED, Manifest.permission.READ_EXTERNAL_STORAGE -> Kind.Photos
            else -> null
        }
    }.distinct()

    /**
     * The dialogs [kinds] are shown in: each [Kind.alone] one by itself (Control,
     * Elevated and usage access are about the phone, not data sent to PCs, and
     * Play wants them apart), then the rest together.
     */
    internal fun groups(kinds: List<Kind>): List<List<Kind>> {
        val distinct = kinds.distinct()
        val alone = distinct.filter { it.alone }.map { listOf(it) }
        val together = distinct.filterNot { it.alone }
        return alone + if (together.isEmpty()) emptyList() else listOf(together)
    }

    internal fun answer(context: Context, ask: Ask, continued: Boolean) {
        if (_asking.value === ask) _asking.value = null
        if (!continued) return ask.declined()
        val app = context.applicationContext
        if (Kind.Apps in ask.kinds) remember(app, Kind.Apps)
        ask.then()
    }

    /** Shows [groups] one after another; [then] runs after the last one's Continue. */
    private fun ask(groups: List<List<Kind>>, then: () -> Unit) {
        if (groups.isEmpty()) return then()
        val rest = groups.drop(1)
        _asking.value = Ask(groups.first()) { ask(rest, then) }
    }

    /** Whether what [kind] is for is already granted, so there's nothing to say first. */
    private fun granted(context: Context, kind: Kind): Boolean = when (kind) {
        Kind.Notifications -> NotificationListener.hasAccess(context)
        Kind.Control -> InputService.enabled(context)
        Kind.UsageAccess -> BankingPause.hasUsageAccess(context)
        Kind.Apps, Kind.Elevated -> remembered(context, kind)
        Kind.Messages, Kind.Calls, Kind.Contacts, Kind.Photos -> false
    }

    private fun load(context: Context): Set<Kind> {
        _remembered.value?.let { return it }
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val kept = Kind.entries.filter { it.remembered && prefs.getBoolean(it.name, false) }.toSet()
        _remembered.compareAndSet(null, kept)
        return _remembered.value ?: kept
    }

    private fun remembered(context: Context, kind: Kind): Boolean = kind in load(context)

    private fun remember(context: Context, kind: Kind) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(kind.name, true) }
        _remembered.value = load(context) + kind
    }

    private fun forget(context: Context, kind: Kind) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { remove(kind.name) }
        _remembered.value = load(context) - kind
    }
}

/** [ActivityResultLauncher.launch] for runtime permissions, after their disclosure (Google Play build). */
fun ActivityResultLauncher<Array<String>>.launchDisclosed(context: Context, permissions: Array<String>) =
    Disclosures.beforePermissions(context, permissions) { launch(it) }

@Composable
internal fun PrivacyChoice(@StringRes title: Int, @StringRes text: Int, answer: (Boolean) -> Unit) {
    AlertDialog(
        onDismissRequest = { answer(false) },
        title = { Text(stringResource(title)) },
        text = { Text(stringResource(text)) },
        confirmButton = { Button(onClick = { answer(true) }) { Text(stringResource(R.string.action_allow)) } },
        dismissButton = { TextButton(onClick = { answer(false) }) { Text(stringResource(R.string.action_decline)) } },
    )
}

/** Shows the disclosure waiting for an answer, if any. Once, at the app's root. */
@Composable
fun DisclosureHost() {
    val ask by Disclosures.asking.collectAsState()
    val current = ask ?: return
    val context = LocalContext.current
    AlertDialog(
        onDismissRequest = { Disclosures.answer(context, current, continued = false) },
        title = { Text(stringResource(current.kinds.first().title)) },
        text = {
            Column(
                verticalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.verticalScroll(rememberScrollState()),
            ) {
                current.kinds.forEachIndexed { i, kind ->
                    // The first one's title is the dialog's.
                    if (i > 0) {
                        Text(stringResource(kind.title), style = MaterialTheme.typography.titleSmall)
                    }
                    Text(stringResource(kind.text), style = MaterialTheme.typography.bodyMedium)
                    // What Elevated does with Assist on demand and Pause for banking apps, in the
                    // builds that have them.
                    if (kind == Disclosures.Kind.Elevated && BuildConfig.BANKING_PAUSE) {
                        Text(stringResource(R.string.disclosure_elevated_pause), style = MaterialTheme.typography.bodyMedium)
                    }
                }
                if (current.kinds.any { it.sharedWithPcs }) {
                    Text(
                        stringResource(R.string.disclosure_private),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (Link.PRIVACY.url.isNotEmpty()) {
                    TextButton(onClick = { Link.open(context, Link.PRIVACY) }) {
                        Text(stringResource(R.string.disclosure_privacy_policy))
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = { Disclosures.answer(context, current, continued = true) }) {
                Text(stringResource(R.string.disclosure_continue))
            }
        },
        dismissButton = {
            TextButton(onClick = { Disclosures.answer(context, current, continued = false) }) {
                Text(stringResource(R.string.action_not_now))
            }
        },
    )
}
