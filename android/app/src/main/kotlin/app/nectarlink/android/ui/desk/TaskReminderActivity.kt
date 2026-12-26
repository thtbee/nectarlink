// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.android.tasks.TaskReminderReceiver
import app.nectarlink.android.tasks.TaskTimes
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.theme.NectarlinkTheme
import java.time.LocalDateTime

/**
 * One reminder of a Desk clock task (#1470), with its answers. A ringing one opens it by
 * itself over the lock screen where Android allows that; a tap on the notification opens it
 * anywhere. While the phone is locked it doesn't say what the task is.
 */
class TaskReminderActivity : ComponentActivity() {
    private var taskId by mutableStateOf<String?>(null)
    private var locked by mutableStateOf(true)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
        taskId = intent.data?.schemeSpecificPart
        locked = isLocked()
        val store = DeskTaskStore.get(this)
        val preferences = Preferences(this)
        setContent {
            val appearance by preferences.appearance.collectAsStateWithLifecycle()
            val tasks by store.tasks.collectAsStateWithLifecycle()
            val task = tasks.firstOrNull { it.id == taskId && it.alerting }
            // Answered here, on the notification or on the clock: nothing left to say.
            LaunchedEffect(task == null) { if (task == null) finishOverlay() }
            NectarlinkTheme(appearance = appearance) {
                Surface(modifier = Modifier.fillMaxSize()) {
                    if (task != null) {
                        TaskReminderScreen(
                            text = if (locked) null else task.text,
                            due = task.due,
                            ringing = task.ringingSince != null,
                            onStop = { store.answer(task.id) },
                            onSnooze = { store.snooze(task.id) },
                            onDone = { store.finish(task.id) },
                        )
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        taskId = intent.data?.schemeSpecificPart
    }

    // Unlocking brings the focus back to it, also when it was shown over the lock screen.
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        locked = isLocked()
    }

    override fun onResume() {
        super.onResume()
        locked = isLocked()
    }

    private fun isLocked(): Boolean = getSystemService(KeyguardManager::class.java)?.isDeviceLocked != false

    companion object {
        internal const val LAUNCH_FLAGS = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS

        internal fun intent(context: Context, id: String): Intent = Intent(context, TaskReminderActivity::class.java)
            .setData(TaskReminderReceiver.data(id))
            .addFlags(LAUNCH_FLAGS)
    }
}

/** What to do and when it was due ([text] null while it's private), with the answers where the thumb is. */
@Composable
internal fun TaskReminderScreen(
    text: String?,
    due: LocalDateTime?,
    ringing: Boolean,
    onStop: () -> Unit,
    onSnooze: () -> Unit,
    onDone: () -> Unit,
) {
    val context = LocalContext.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(24.dp),
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(20.dp, Alignment.CenterVertically),
            modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
        ) {
            Box(contentAlignment = Alignment.Center, modifier = Modifier.size(96.dp).background(colors.primaryContainer, CircleShape)) {
                Icon(
                    painterResource(NectarIcons.forRing(ringing)),
                    contentDescription = null,
                    tint = colors.onPrimaryContainer,
                    modifier = Modifier.size(44.dp),
                )
            }
            Text(
                text ?: stringResource(R.string.desk_task_reminder),
                style = MaterialTheme.typography.headlineSmall,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            if (due != null) {
                val time = remember(due, locale) { TaskTimes.text(context, locale, due, LocalDateTime.now()) }
                Text(
                    stringResource(R.string.desk_task_due, time),
                    style = MaterialTheme.typography.bodyLarge,
                    color = colors.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        }
        val wide = Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(top = 12.dp)
        if (ringing) {
            Button(onClick = onStop, modifier = wide.heightIn(min = 64.dp)) {
                Text(stringResource(R.string.action_stop), style = MaterialTheme.typography.titleLarge)
            }
        }
        FilledTonalButton(onClick = onSnooze, modifier = wide.heightIn(min = 56.dp)) {
            Text(stringResource(R.string.desk_task_snooze))
        }
        if (ringing) {
            FilledTonalButton(onClick = onDone, modifier = wide.heightIn(min = 56.dp)) { Text(stringResource(R.string.action_done)) }
        } else {
            Button(onClick = onDone, modifier = wide.heightIn(min = 56.dp)) { Text(stringResource(R.string.action_done)) }
        }
    }
}
