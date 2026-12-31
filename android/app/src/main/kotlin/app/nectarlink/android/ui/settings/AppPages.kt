// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.os.Build
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.ConfirmDialog
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.android.ui.AppLanguage
import app.nectarlink.android.ui.Link
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardRadius
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.customHomeCardColors
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.normalizeHomeCardHex
import app.nectarlink.android.update.UpdateRows
import app.nectarlink.android.update.UpdateCheckRow
import app.nectarlink.android.widget.WidgetSetupActivity

/** Which side the app starts from in Arabic and Persian (#1696); the screen turns at once. */
@Composable
private fun SettingsCardScope.DirectionRow(env: SettingsEnv) {
    SegmentRow(
        key = SettingRow.DIRECTION.key,
        title = stringResource(R.string.settings_direction),
        hint = stringResource(R.string.settings_direction_hint),
        options = listOf(
            "" to stringResource(R.string.settings_direction_language),
            Appearance.LEFT_TO_RIGHT to stringResource(R.string.settings_direction_ltr),
        ),
        selected = env.appearance.direction,
        wrap = true,
        onSelect = { value -> env.onAppearance { it.copy(direction = value) } },
    )
}

/**
 * Appearance: the app's language first (with its direction in Arabic and Persian), then the
 * theme (four looks as tiles, the mode, and the colour choices the look has), then what Home
 * shows, and the widgets on the phone's own home screen.
 */
@Composable
internal fun AppearancePage(env: SettingsEnv) {
    val appearance = env.appearance
    val context = LocalContext.current
    val rightToLeft = AppLanguage.readsRightToLeft(LocalConfiguration.current)
    // Only Android 13 and newer let the app pick its language; before, it follows the phone.
    if (!AppLanguage.supported && rightToLeft) {
        SettingsGroup(null) { DirectionRow(env) }
    }
    if (AppLanguage.supported) {
        var picking by remember { mutableStateOf(false) }
        val current = remember { AppLanguage.current(context) }
        val system = stringResource(R.string.mode_system)
        SettingsGroup(null) {
            PickRow(
                key = SettingRow.LANGUAGE.key,
                title = stringResource(R.string.settings_language),
                value = AppLanguage.languages.firstOrNull { it.first == current }?.second ?: system,
                icon = NectarIcons.Pref.Language,
                onClick = { picking = true },
            )
            if (rightToLeft) DirectionRow(env)
        }
        if (picking) {
            ChoiceSheet(
                title = stringResource(R.string.settings_language),
                options = listOf("" to system) + AppLanguage.languages,
                selected = current,
                onSelect = { tag ->
                    picking = false
                    AppLanguage.set(context, tag)
                },
                onDismiss = { picking = false },
            )
        }
    }

    val bloomLike = appearance.theme == "bloom" || appearance.theme == "glass"
    val artwork = appearance.seed == "artwork"
    val wallpaper = appearance.dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    SettingsGroup(stringResource(R.string.settings_theme)) {
        BlockRow(SettingRow.THEME.key) {
            ThemeTiles(appearance.theme) { value -> env.onAppearance { it.copy(theme = value) } }
        }
        SegmentRow(
            key = SettingRow.MODE.key,
            title = stringResource(R.string.settings_mode),
            options = listOf(
                "system" to stringResource(R.string.mode_system),
                "light" to stringResource(R.string.mode_light),
                "dark" to stringResource(R.string.mode_dark),
            ),
            selected = appearance.mode,
            onSelect = { value -> env.onAppearance { it.copy(mode = value) } },
        )
        if (bloomLike && !artwork && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            SwitchRow(
                key = SettingRow.WALLPAPER_COLORS.key,
                title = stringResource(R.string.settings_dynamic_color),
                hint = null,
                checked = appearance.dynamicColor,
                onCheckedChange = { on -> env.onAppearance { it.copy(dynamicColor = on) } },
            )
        }
        if (bloomLike && !artwork && !wallpaper) {
            BlockRow(SettingRow.SWATCHES.key) {
                Text(stringResource(R.string.settings_color_swatches), style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium))
                Swatches(appearance.seed) { name -> env.onAppearance { it.copy(dynamicColor = false, seed = name) } }
            }
        }
        if (bloomLike) {
            SwitchRow(
                key = SettingRow.ARTWORK_COLOR.key,
                title = stringResource(R.string.settings_theme_artwork_color),
                hint = stringResource(R.string.settings_theme_artwork_body),
                checked = artwork,
                onCheckedChange = { on -> env.onAppearance { it.copy(seed = if (on) "artwork" else Tokens.DEFAULT_SEED) } },
            )
        }
        // Pure black where the look can be black: Graphite's slate, Hive's comb, or the Black colour.
        val blackSwatch = bloomLike && !wallpaper && appearance.seed == "black"
        if ((appearance.theme == "graphite" || appearance.theme == "hive" || blackSwatch) && appearance.mode != "light") {
            SwitchRow(
                key = SettingRow.AMOLED.key,
                title = stringResource(R.string.settings_amoled),
                hint = stringResource(R.string.settings_amoled_hint),
                checked = appearance.amoled,
                onCheckedChange = { on -> env.onAppearance { it.copy(amoled = on) } },
            )
        }
        if (appearance.theme == "hive") {
            SwitchRow(
                key = SettingRow.COMB.key,
                title = stringResource(R.string.settings_comb_motion),
                hint = stringResource(R.string.settings_comb_motion_hint),
                checked = appearance.combMotion,
                onCheckedChange = { on -> env.onAppearance { it.copy(combMotion = on) } },
            )
        }
    }

    SettingsGroup(stringResource(R.string.home_title)) {
        HomeCardColorRow(appearance.homeCardSeed) { seed -> env.onAppearance { it.copy(homeCardSeed = seed) } }
        SwitchRow(
            key = SettingRow.NOW_PLAYING.key,
            title = stringResource(R.string.settings_show_now_playing),
            hint = null,
            checked = env.showNowPlaying,
            onCheckedChange = env.onShowNowPlaying,
        )
        ActionRow(
            key = SettingRow.RESET_HOME.key,
            title = stringResource(R.string.settings_reset_home_all),
            hint = stringResource(R.string.settings_reset_home_all_hint),
            button = stringResource(R.string.home_reset),
            outlined = true,
            onClick = env.onResetHomeAll,
        )
    }

    SettingsGroup(null) {
        NavRow(
            key = SettingRow.WIDGETS.key,
            title = stringResource(R.string.widget_settings_title),
            hint = stringResource(R.string.widget_settings_hint),
            onClick = { context.startActivity(WidgetSetupActivity.listIntent(context)) },
        )
    }
}

/** The four looks as small previews, two by two: each tile is one radio button. */
@Composable
private fun ThemeTiles(selected: String, onSelect: (String) -> Unit) {
    // Hive with Pure black on previews its warm blacks.
    val hiveBlack = LocalHiveAmoled.current
    val honey = Tokens.bloomSeeds.getValue(Tokens.DEFAULT_SEED).light
    val hive = if (hiveBlack) Tokens.hiveCombBlack else Tokens.hiveComb
    // The page, a card on it and the main button.
    val tiles = listOf(
        Triple("bloom", stringResource(R.string.theme_bloom), listOf(honey.surfaceContainer, honey.surface, honey.primary)),
        Triple(
            "graphite",
            stringResource(R.string.theme_graphite),
            Tokens.graphitePaper.let { listOf(it.surface, it.surfaceContainerHighest, it.primary) },
        ),
        Triple("hive", stringResource(R.string.theme_hive), listOf(hive.surface, hive.surfaceContainer, hive.primary)),
        // Glass is a name, the same in every language, and has no palette of its own to take these from.
        Triple("glass", "Glass", listOf(Color(0xFFDCE6F2), Color(0xFFC6D4E6), Color(0xFF3D5A80))),
    )
    val label = stringResource(R.string.settings_theme)
    Column(
        Modifier.selectableGroup().semantics { contentDescription = label },
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        tiles.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                pair.forEach { (value, name, colors) ->
                    ThemeTile(name, colors, value == selected, Modifier.weight(1f), edge = hiveBlack && value == "hive") {
                        onSelect(value)
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemeTile(
    name: String,
    colors: List<Color>,
    selected: Boolean,
    modifier: Modifier,
    edge: Boolean = false,
    onSelect: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val radius = (cardRadius() - 6.dp).coerceAtLeast(3.dp)
    val shape = RoundedCornerShape(radius)
    Column(
        modifier
            .clip(shape)
            .border(if (selected) BorderStroke(2.dp, scheme.primary) else BorderStroke(1.dp, scheme.outlineVariant), shape)
            .selectable(selected = selected, role = Role.RadioButton, onClick = onSelect)
            .padding(10.dp),
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.Bottom,
            modifier = Modifier
                .fillMaxWidth()
                .height(44.dp)
                .clip(RoundedCornerShape(8.dp))
                .drawBehind { drawRect(colors[0]) }
                // A black preview on a black page needs its edge.
                .then(if (edge) Modifier.border(1.dp, scheme.outlineVariant, RoundedCornerShape(8.dp)) else Modifier)
                .padding(7.dp),
        ) {
            Box(Modifier.weight(1f).height(8.dp).clip(RoundedCornerShape(4.dp)).drawBehind { drawRect(colors[1]) })
            Box(Modifier.weight(0.5f).height(8.dp).clip(RoundedCornerShape(4.dp)).drawBehind { drawRect(colors[2]) })
        }
        Spacer(Modifier.height(8.dp))
        Text(name, style = MaterialTheme.typography.labelLarge)
    }
}

/** Bloom's colours: each a 48 dp target around a 36 dp swatch. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Swatches(seed: String, onSelect: (String) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    FlowRow(Modifier.selectableGroup(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Tokens.bloomSeeds.forEach { (name, swatch) ->
            val isSelected = seed == name
            val label = stringResource(bloomSeedLabel(name))
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .selectable(selected = isSelected, role = Role.RadioButton) { onSelect(name) }
                    .semantics { contentDescription = label },
            ) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(36.dp)
                        .drawBehind {
                            drawCircle(swatch.color)
                            val stroke = (if (isSelected) 2.5.dp else 1.dp).toPx()
                            drawCircle(
                                color = if (isSelected) scheme.onSurface else scheme.outlineVariant,
                                radius = (size.minDimension - stroke) / 2f,
                                style = androidx.compose.ui.graphics.drawscope.Stroke(stroke),
                            )
                        },
                ) {
                    if (isSelected) {
                        Icon(
                            painterResource(NectarIcons.CheckLight),
                            contentDescription = null,
                            tint = if (name == "black") Color.White else Color.Black,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        }
    }
}

internal fun bloomSeedLabel(seed: String?) = when (seed) {
    null -> R.string.settings_home_card_color_default
    "black" -> R.string.settings_seed_black
    "lavender" -> R.string.settings_seed_lavender
    "ocean" -> R.string.settings_seed_ocean
    "sage" -> R.string.settings_seed_sage
    else -> R.string.settings_seed_honey
}

/** Home's card colour: follow the theme, a preset, or a colour of your own. */
@Composable
private fun SettingsCardScope.HomeCardColorRow(seed: String?, onSelect: (String?) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    var custom by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(R.string.settings_home_card_color)
    val customHex = normalizeHomeCardHex(seed)
    PickRow(
        key = SettingRow.HOME_CARD_COLOR.key,
        title = title,
        value = customHex ?: stringResource(bloomSeedLabel(seed)),
        onClick = { picking = true },
    )
    if (picking) {
        val customKey = "custom"
        ChoiceSheet(
            title = title,
            options = (listOf(null) + Tokens.bloomSeeds.keys).map { (it ?: "") to stringResource(bloomSeedLabel(it)) } +
                (customKey to stringResource(R.string.settings_home_card_color_custom)),
            selected = if (customHex != null) customKey else seed.orEmpty(),
            onSelect = { value ->
                picking = false
                when (value) {
                    customKey -> custom = true
                    "" -> onSelect(null)
                    else -> onSelect(value)
                }
            },
            onDismiss = { picking = false },
        )
    }
    if (custom) {
        var input by rememberSaveable(customHex) { mutableStateOf(customHex.orEmpty()) }
        val hex = normalizeHomeCardHex(input)
        val preview = remember(hex) { customHomeCardColors(hex) }
        AlertDialog(
            onDismissRequest = { custom = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.settings_home_card_color_custom)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedTextField(
                        value = input,
                        onValueChange = { input = it },
                        label = { Text(stringResource(R.string.settings_home_card_color_hex)) },
                        placeholder = { Text("#7C3AED") },
                        supportingText = { Text("#RRGGBB") },
                        singleLine = true,
                        isError = input.isNotBlank() && hex == null,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (preview != null) {
                        Surface(
                            color = preview.background,
                            contentColor = preview.ink,
                            shape = MaterialTheme.shapes.medium,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(title, modifier = Modifier.padding(16.dp)) }
                    }
                }
            },
            confirmButton = {
                TextButton(enabled = hex != null, onClick = {
                    onSelect(hex)
                    custom = false
                }) { Text(stringResource(R.string.action_done)) }
            },
            dismissButton = { TextButton(onClick = { custom = false }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}

/**
 * Storage and privacy: the histories and how long they're kept, the caches with their
 * Clear buttons, the settings file, and what NectarLink sends (the daily count, the privacy policy on Play).
 */
@Composable
internal fun StoragePage(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    SettingsGroup(stringResource(R.string.settings_group_history)) {
        InfoRow(
            key = SettingRow.NOTIFICATION_HISTORY.key,
            title = stringResource(R.string.data_notifications_title),
            hint = stringResource(R.string.data_notifications_subtitle),
        )
        val count = state.clipboardHistory.size
        var askClipboard by remember { mutableStateOf(false) }
        var askTimeline by remember { mutableStateOf(false) }
        SwitchRow(
            key = SettingRow.CLIPBOARD_HISTORY.key,
            title = stringResource(R.string.data_clipboard_title),
            hint = if (count > 0) {
                stringResource(R.string.data_clipboard_subtitle) + " " + pluralStringResource(R.plurals.data_clipboard_count, count, count)
            } else {
                stringResource(R.string.data_clipboard_subtitle)
            },
            checked = state.clipboardHistoryEnabled,
            onCheckedChange = env.onSetClipboardHistoryEnabled,
            action = if (count > 0) RowAction(stringResource(R.string.data_action_clear)) { askClipboard = true } else null,
        )
        var picking by remember { mutableStateOf(false) }
        PickRow(
            key = SettingRow.TIMELINE.key,
            title = stringResource(R.string.data_timeline_title),
            hint = stringResource(R.string.data_timeline_subtitle),
            value = stringResource(timelineLabel(state.timelineRetentionDays)),
            action = if (state.timeline.isNotEmpty() || state.timelineTotal > 0u) {
                RowAction(stringResource(R.string.data_action_clear)) { askTimeline = true }
            } else {
                null
            },
            onClick = { picking = true },
        )
        if (picking) {
            ChoiceSheet(
                title = stringResource(R.string.data_timeline_title),
                options = listOf(30u, 90u, 365u, 0u).map { it.toString() to stringResource(timelineLabel(it)) },
                selected = state.timelineRetentionDays.toString(),
                onSelect = { value ->
                    picking = false
                    value.toUIntOrNull()?.let(env.onSetTimelineRetentionDays)
                },
                onDismiss = { picking = false },
            )
        }
        val deskTasks = remember(context) { DeskTaskStore.get(context) }
        val tasks by deskTasks.tasks.collectAsStateWithLifecycle()
        var askTasks by remember { mutableStateOf(false) }
        ActionRow(
            key = SettingRow.DESK_TASKS.key,
            title = stringResource(R.string.data_desk_tasks_title),
            hint = stringResource(R.string.data_desk_tasks_subtitle),
            button = if (tasks.isNotEmpty()) stringResource(R.string.data_action_clear) else null,
            onClick = { askTasks = true },
        )
        if (askTasks) {
            ConfirmDialog(
                title = stringResource(R.string.data_desk_tasks_clear_title),
                text = stringResource(R.string.data_desk_tasks_clear_text),
                confirm = stringResource(R.string.data_action_clear),
                onConfirm = {
                    askTasks = false
                    deskTasks.clear()
                },
                onDismiss = { askTasks = false },
            )
        }
        if (askClipboard) {
            ConfirmDialog(
                title = stringResource(R.string.clipboard_clear_title),
                text = stringResource(R.string.clipboard_clear_text),
                confirm = stringResource(R.string.data_action_clear),
                onConfirm = {
                    askClipboard = false
                    env.onClearClipboardHistory()
                },
                onDismiss = { askClipboard = false },
            )
        }
        if (askTimeline) {
            ConfirmDialog(
                title = stringResource(R.string.timeline_clear_title),
                text = stringResource(R.string.timeline_clear_text),
                confirm = stringResource(R.string.data_action_clear),
                onConfirm = {
                    askTimeline = false
                    env.onClearTimeline()
                },
                onDismiss = { askTimeline = false },
            )
        }
    }
    SettingsGroup(stringResource(R.string.settings_group_caches)) {
        val clear = stringResource(R.string.data_action_clear)
        ActionRow(
            key = SettingRow.MESSAGE_CACHE.key,
            title = stringResource(R.string.data_messages_title),
            hint = stringResource(R.string.data_messages_subtitle),
            button = if (state.cachedMmsFiles > 0) clear else null,
            onClick = env.onClearMessageCache,
        )
        ActionRow(
            key = SettingRow.PHOTO_CACHE.key,
            title = stringResource(R.string.data_photos_title),
            hint = stringResource(R.string.data_photos_subtitle),
            button = if (state.cachedPhotoFiles > 0) clear else null,
            onClick = env.onClearPhotoCache,
        )
        ActionRow(
            key = SettingRow.RECEIVED_HISTORY.key,
            title = stringResource(R.string.data_received_files_title),
            hint = stringResource(R.string.data_received_files_subtitle),
            button = if (state.receivedFileRecords > 0 || state.transfers.isNotEmpty()) clear else null,
            onClick = env.onClearReceivedFileHistory,
        )
        StartEmptyRows(context)
        ActionRow(
            key = SettingRow.CLEAR_EVERYTHING.key,
            title = stringResource(R.string.data_clear_everything_button),
            hint = stringResource(R.string.data_clear_everything_hint),
            button = clear,
            danger = true,
            onClick = env.askClearEverything,
        )
    }
    SettingsFileGroup(state)
    SettingsGroup(stringResource(R.string.settings_group_privacy)) {
        var daily by remember { mutableStateOf(app.nectarlink.android.diag.Reports.dailyCountOn(context)) }
        SwitchRow(
            key = SettingRow.DAILY_COUNT.key,
            title = stringResource(R.string.settings_daily_count_title),
            hint = stringResource(R.string.settings_daily_count_body),
            checked = daily,
            onCheckedChange = {
                daily = it
                app.nectarlink.android.diag.Reports.setDailyCount(context, it)
            },
        )
        // The website's privacy page: the Google Play build links it (Play asks for it in the app).
        if (env.rowContext.privacyPage) {
            LinkRow(
                key = SettingRow.PRIVACY_POLICY.key,
                title = stringResource(R.string.disclosure_privacy_policy),
                hint = stringResource(R.string.settings_privacy_body),
                onClick = { Link.open(context, Link.PRIVACY) },
            )
        }
    }
}

/**
 * Help and about: Report a problem and Your reports first, the guides, the version and
 * its updates (GitHub build), where to talk to people, and Quit NectarLink last.
 */
@Composable
internal fun HelpPage(env: SettingsEnv) {
    val context = LocalContext.current
    SettingsGroup(null) {
        NavRow(
            key = SettingRow.REPORT.key,
            title = stringResource(R.string.report_title),
            hint = stringResource(R.string.report_entry_body),
            icon = NectarIcons.Pref.Report,
            onClick = env.onReportProblem,
        )
        NavRow(
            key = SettingRow.YOUR_REPORTS.key,
            title = stringResource(R.string.your_reports_title),
            icon = NectarIcons.Pref.Reports,
            onClick = env.onYourReports,
        )
        LinkRow(
            key = SettingRow.GUIDE.key,
            title = stringResource(R.string.guide_title),
            icon = NectarIcons.Pref.Guide,
            external = false,
            onClick = env.onOpenFeaturesGuide,
        )
        LinkRow(
            key = SettingRow.WALKTHROUGH.key,
            title = stringResource(R.string.guide_open_walkthrough),
            icon = NectarIcons.Pref.Walkthrough,
            external = false,
            onClick = env.onOpenWalkthrough,
        )
    }
    SettingsGroup(stringResource(R.string.settings_about)) {
        InfoRow(
            key = "help.version",
            title = stringResource(R.string.about_version, BuildConfig.VERSION_NAME),
            hint = when (BuildConfig.STORE) {
                "play" -> stringResource(R.string.settings_updates_from_play)
                "fdroid" -> stringResource(R.string.settings_updates_from_fdroid)
                else -> null
            },
        )
        UpdateCheckRow(env.updater)
        NavRow(
            key = SettingRow.LICENSES.key,
            title = stringResource(R.string.licenses_title),
            onClick = { env.go(SettingsPage.Sub(SettingsSub.LICENSES)) },
        )
    }
    UpdateRows(env.updater, stringResource(R.string.settings_group_updates))
    SettingsGroup(stringResource(R.string.community_title)) {
        LinkRow(
            key = SettingRow.DISCORD.key,
            title = stringResource(R.string.community_discord_title),
            // The Play build's doesn't promise early builds (they're GitHub's).
            hint = stringResource(if (BuildConfig.PLAY) R.string.community_discord_body_play else R.string.community_discord_body),
            onClick = { Link.open(context, Link.DISCORD) },
        )
        LinkRow(
            key = SettingRow.X.key,
            title = stringResource(R.string.community_x_title),
            hint = stringResource(R.string.community_x_body),
            onClick = { Link.open(context, Link.X) },
        )
        // The code (with its APKs) and donations aren't linked from the Play build.
        if (!BuildConfig.PLAY) {
            LinkRow(
                key = SettingRow.GITHUB.key,
                title = stringResource(R.string.community_github_title),
                onClick = { Link.open(context, Link.REPO) },
            )
            LinkRow(
                key = SettingRow.SUPPORT.key,
                title = stringResource(R.string.support_title),
                hint = stringResource(R.string.support_body),
                onClick = { Link.open(context, Link.DONATE) },
            )
        }
    }
    SettingsGroup(null) {
        ActionRow(
            key = SettingRow.QUIT.key,
            title = stringResource(R.string.app_quit),
            hint = stringResource(R.string.settings_quit_hint),
            button = stringResource(R.string.app_quit_confirm_action),
            danger = true,
            onClick = env.askQuit,
        )
    }
}
