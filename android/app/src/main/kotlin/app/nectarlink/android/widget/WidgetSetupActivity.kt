// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Activity
import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.settings.BlockRow
import app.nectarlink.android.ui.settings.ChoiceChips
import app.nectarlink.android.ui.settings.NavRow
import app.nectarlink.android.ui.settings.PageNote
import app.nectarlink.android.ui.settings.RadioOption
import app.nectarlink.android.ui.settings.SettingsGroup
import app.nectarlink.android.ui.settings.SettingsPage
import app.nectarlink.android.ui.settings.SettingsPageFrame
import app.nectarlink.android.ui.settings.SettingsSection
import app.nectarlink.android.ui.theme.NectarlinkTheme

/**
 * A home-screen widget's colours, actions and PC (#1442). The launcher opens it for one widget
 * (touch and hold it, then its pencil or Settings), and Settings › Appearance opens it with the
 * list of the widgets there are, for launchers that offer no such button. Every change is on the
 * widget at once.
 */
class WidgetSetupActivity : ComponentActivity() {
    /** The widgets on the home screen, read again each time this comes back to the front. */
    private var placed by mutableStateOf<List<Pair<Int, WidgetKind>>>(emptyList())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val fromLauncher = intent?.action == AppWidgetManager.ACTION_APPWIDGET_CONFIGURE
        val asked = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
            ?: AppWidgetManager.INVALID_APPWIDGET_ID
        // Another app can open this too: only for a widget that is NectarLink's.
        val kind = if (fromLauncher) WidgetKind.of(this, asked) else null
        if (fromLauncher && kind == null) {
            setResult(Activity.RESULT_CANCELED)
            finish()
            return
        }
        // Before Android 12 the launcher opens this as the widget is added, and takes it away again
        // without a yes: leaving this in any way keeps the widget as it shows.
        if (fromLauncher) setResult(Activity.RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, asked))
        val app = application as NectarlinkApplication
        app.core.start()
        placed = placedWidgets()
        enableEdgeToEdge()
        setContent {
            val appearance by Widgets.appearance(this).collectAsStateWithLifecycle()
            val state by app.core.state.collectAsStateWithLifecycle()
            var open by rememberSaveable { mutableIntStateOf(if (fromLauncher) asked else NONE) }
            NectarlinkTheme(appearance = appearance, mediaSeedColor = state.activeMediaColor) {
                Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    Box(Modifier.safeDrawingPadding()) {
                        val shown = if (fromLauncher) kind else placed.firstOrNull { it.first == open }?.second
                        if (shown == null) {
                            WidgetList(placed, state, onOpen = { open = it }, onBack = ::finish)
                        } else {
                            val leave: () -> Unit = {
                                if (fromLauncher) {
                                    finish()
                                } else {
                                    open = NONE
                                }
                            }
                            BackHandler(enabled = !fromLauncher) { leave() }
                            WidgetSetup(open, shown, state, onDone = leave)
                        }
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        placed = placedWidgets()
    }

    private fun placedWidgets(): List<Pair<Int, WidgetKind>> =
        WidgetKind.entries.flatMap { kind -> WidgetConfigs.placed(this, kind).map { it to kind } }

    companion object {
        private const val NONE = AppWidgetManager.INVALID_APPWIDGET_ID

        /** The list of the widgets on the home screen. */
        fun listIntent(context: Context): Intent = Intent(context, WidgetSetupActivity::class.java)
    }
}

/** The widgets on the home screen, each with its colours and, with more than one, its PC. */
@Composable
internal fun WidgetList(placed: List<Pair<Int, WidgetKind>>, state: CoreState, onOpen: (Int) -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    SetupFrame(stringResource(R.string.widget_settings_title), onBack) {
        if (placed.isEmpty()) {
            PageNote(stringResource(R.string.widget_settings_empty))
            return@SetupFrame
        }
        val several = Widgets.pcs(state).size > 1
        SettingsGroup(null) {
            for ((id, kind) in placed) {
                val pc = when {
                    !kind.ofOnePc -> null
                    Widgets.pcIsGone(context, id, state) -> stringResource(R.string.widget_pc_gone)
                    several -> Widgets.pcFor(context, id, state)?.name?.takeIf { it.isNotBlank() }
                    else -> null
                }
                NavRow(
                    key = "widget.$id",
                    title = stringResource(kind.title),
                    hint = pc,
                    value = stringResource(WidgetConfigs.of(context, id).look.label),
                    onClick = { onOpen(id) },
                )
            }
        }
    }
}

/** One widget as it looks now, and under it everything there is to pick for it. */
@Composable
internal fun WidgetSetup(widgetId: Int, kind: WidgetKind, state: CoreState, onDone: () -> Unit) {
    val context = LocalContext.current
    var config by remember(widgetId) { mutableStateOf(WidgetConfigs.of(context, widgetId)) }
    var pcId by remember(widgetId) { mutableStateOf(Widgets.pickedPc(context, widgetId)) }

    fun change(next: WidgetConfig) {
        if (next == config) return
        config = next
        WidgetConfigs.save(context, widgetId, next)
        Widgets.redraw(context)
    }

    SetupFrame(
        title = stringResource(kind.title),
        onBack = onDone,
        actions = { TextButton(onClick = onDone) { Text(stringResource(R.string.action_done)) } },
    ) {
        WidgetPreview(widgetId, kind, config, pcId, state)

        val looks = WidgetLook.offered().map { it.key to stringResource(it.label) }
        // A widget from before still has the honey its layout came with.
        val look = if (config.look == WidgetLook.AS_PLACED) WidgetLook.HONEY else config.look
        val colorTitle = stringResource(R.string.settings_color_swatches)
        SettingsGroup(colorTitle) {
            BlockRow("widget.look") {
                ChoiceChips(
                    options = looks,
                    selected = look.key,
                    contentLabel = colorTitle,
                    onSelect = { key -> if (key != look.key) WidgetLook.byKey(key)?.let { change(config.withLook(it)) } },
                )
            }
        }

        if (kind.choices.isNotEmpty()) {
            SettingsGroup(stringResource(R.string.home_choose_items)) {
                val shown = config.actionsOf(kind)
                // The two rows of From your PC keep their places.
                val ordered = kind != WidgetKind.FROM_PC
                for (action in if (ordered) shown + (kind.choices - shown.toSet()) else kind.choices) {
                    BlockRow("widget.${action.key}") {
                        ActionChoice(
                            action = action,
                            place = shown.indexOf(action),
                            count = shown.size,
                            ordered = ordered,
                            onToggle = { change(config.toggled(kind, action)) },
                            onMove = { up -> change(config.moved(kind, action, up)) },
                        )
                    }
                }
            }
            if (kind != WidgetKind.FROM_PC) PageNote(stringResource(R.string.widget_actions_order))
        }

        val pcs = Widgets.pcs(state)
        val gone = pcId != null && pcs.none { it.id == pcId }
        if (kind.ofOnePc && (pcs.size > 1 || gone && pcs.isNotEmpty())) {
            // Unlock PC asks at its first tap until one is picked; the others show the first PC until then.
            val current = pcId?.takeUnless { gone }
                ?: if (gone || kind == WidgetKind.UNLOCK) null else Widgets.primaryPc(state)?.id
            SettingsGroup(stringResource(R.string.widget_choose_pc)) {
                for (pc in pcs) {
                    RadioOption(
                        label = pc.name.ifBlank { stringResource(R.string.your_pc) },
                        selected = pc.id == current,
                        onSelect = {
                            pcId = pc.id
                            Widgets.choosePc(context, widgetId, pc.id)
                        },
                    )
                }
            }
        }
    }
}

/** An action to tick, and with its [place] among the shown ones two buttons that move it. */
@Composable
private fun ActionChoice(
    action: WidgetAction,
    place: Int,
    count: Int,
    ordered: Boolean,
    onToggle: () -> Unit,
    onMove: (up: Boolean) -> Unit,
) {
    val on = place >= 0
    val label = stringResource(action.label)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            // The whole row ticks it, so TalkBack reads what the box is for. The last one stays on.
            modifier = Modifier
                .weight(1f)
                .toggleable(value = on, enabled = !(on && count == 1), role = Role.Checkbox) { onToggle() }
                .heightIn(min = 40.dp),
        ) {
            Checkbox(checked = on, onCheckedChange = null, enabled = !(on && count == 1))
            Icon(
                painterResource(action.icon),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 14.dp).size(NectarIconSize.Md),
            )
            Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(start = 14.dp))
        }
        if (on && ordered && count > 1) {
            IconButton(onClick = { onMove(true) }, enabled = place > 0) {
                Icon(
                    painterResource(NectarIcons.ArrowUp),
                    contentDescription = stringResource(R.string.home_move_card_up, label),
                    modifier = Modifier.size(NectarIconSize.Sm),
                )
            }
            IconButton(onClick = { onMove(false) }, enabled = place < count - 1) {
                Icon(
                    painterResource(NectarIcons.ArrowDown),
                    contentDescription = stringResource(R.string.home_move_card_down, label),
                    modifier = Modifier.size(NectarIconSize.Sm),
                )
            }
        }
    }
}

/**
 * The widget itself, drawn by the same code as on the home screen and at its size there. Only to
 * look at: it takes no taps, no focus and says nothing to TalkBack, which reads the choices.
 */
@Composable
private fun WidgetPreview(widgetId: Int, kind: WidgetKind, config: WidgetConfig, pcId: String?, state: CoreState) {
    val context = LocalContext.current
    val provider = remember(kind) { kind.provider.getDeclaredConstructor().newInstance() }
    val placed = remember(widgetId) {
        runCatching { AppWidgetManager.getInstance(context)?.getAppWidgetOptions(widgetId) }.getOrNull() ?: Bundle()
    }
    BoxWithConstraints(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .clip(RoundedCornerShape(24.dp))
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .padding(20.dp),
    ) {
        val width = (Widgets.widthDp(placed).takeIf { it > 0 } ?: kind.width).dp.coerceAtMost(maxWidth)
        val height = (Widgets.heightDp(placed).takeIf { it > 0 } ?: kind.height).dp.coerceAtMost(280.dp)
        val views = remember(widgetId, kind, config, pcId, state, width, height) {
            val size = Bundle().apply {
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, width.value.toInt())
                putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, width.value.toInt())
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, height.value.toInt())
                putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, height.value.toInt())
            }
            runCatching { provider.render(context, widgetId, size, state, config) }.getOrNull()
        }
        AndroidView(
            factory = {
                FrameLayout(it).apply {
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                    descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                }
            },
            update = { frame ->
                frame.removeAllViews()
                views?.let { drawn -> runCatching { frame.addView(drawn.apply(frame.context, frame)) } }
            },
            modifier = Modifier.size(width, height),
        )
        // Over it, so a tap doesn't ring the PC.
        Box(
            Modifier.matchParentSize().pointerInput(Unit) {
                awaitPointerEventScope { while (true) awaitPointerEvent() }
            },
        )
    }
}

/** A page like the ones in Settings, on its own. */
@Composable
private fun SetupFrame(
    title: String,
    onBack: () -> Unit,
    actions: @Composable () -> Unit = {},
    content: @Composable () -> Unit,
) = SettingsPageFrame(
    page = SettingsPage.Section(SettingsSection.APPEARANCE),
    title = title,
    onBack = onBack,
    highlight = null,
    onHighlightShown = {},
    bottomPadding = 24.dp,
    actions = actions,
) { content() }
