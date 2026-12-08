// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay

/**
 * Search: every row's title, hint and place, and a few plain terms. A result shows
 * where it lives ("Studio PC", "Connection") and lands on its row, which lights up.
 */
@Composable
internal fun SettingsSearchPage(
    context: RowContext,
    devices: List<SettingsDevice>,
    bottomPadding: Dp,
    onBack: () -> Unit,
    onOpen: (SettingsLink) -> Unit,
    modifier: Modifier = Modifier,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val resources = LocalResources.current
    val hits = remember(query, context, devices, resources) {
        searchRows(query, context, devices) { resources.getString(it) }
    }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val reduced = LocalReducedMotion.current
    LaunchedEffect(Unit) {
        // Once the page has slid in, the keyboard comes up.
        delay(if (reduced) 0 else 280)
        runCatching { focus.requestFocus() }
    }
    Column(modifier.fillMaxSize()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth().height(64.dp).padding(start = 4.dp, end = 12.dp),
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                Icon(painterResource(NectarIcons.Pref.Back), contentDescription = stringResource(R.string.action_back))
            }
            SearchBox(
                query = query,
                onQuery = { query = it },
                focus = focus,
                onDone = { keyboard?.hide() },
                modifier = Modifier.weight(1f),
            )
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f))
        Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.TopCenter) {
            Column(
                Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Column(
                    Modifier
                        .widthIn(max = 720.dp)
                        .fillMaxWidth()
                        .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = bottomPadding),
                ) {
                    when {
                        query.isBlank() -> PageNote(stringResource(R.string.settings_search_try))
                        hits.isEmpty() -> Text(
                            stringResource(R.string.settings_search_none),
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 24.dp).testTag("settings-search-none"),
                        )
                        else -> SettingsCardColumn {
                            hits.take(MAX_RESULTS).forEach { hit ->
                                SearchResultRow(hit, query) {
                                    keyboard?.hide()
                                    onOpen(hit.link)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** Plenty for any query that means something; a single letter stops here. */
private const val MAX_RESULTS = 40

@Composable
private fun SearchBox(
    query: String,
    onQuery: (String) -> Unit,
    focus: FocusRequester,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    val shape = RoundedCornerShape(if (graphite) 3.dp else 24.dp)
    val label = stringResource(R.string.settings_search)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        modifier = modifier
            .heightIn(min = 48.dp)
            .clip(shape)
            .then(
                if (graphite) {
                    Modifier.border(BorderStroke(1.dp, scheme.outlineVariant), shape)
                } else {
                    Modifier.drawBehind { drawRect(scheme.surfaceContainerHigh) }
                },
            )
            .padding(start = 14.dp, end = 4.dp),
    ) {
        Icon(painterResource(NectarIcons.Pref.Search), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(22.dp))
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            if (query.isEmpty()) {
                Text(label, style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant)
            }
            BasicTextField(
                value = query,
                onValueChange = onQuery,
                singleLine = true,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = scheme.onSurface),
                cursorBrush = SolidColor(scheme.primary),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { onDone() }),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focus)
                    .semantics { contentDescription = label }
                    .testTag("settings-search-input"),
            )
        }
        if (query.isNotEmpty()) {
            IconButton(onClick = { onQuery("") }, modifier = Modifier.size(40.dp)) {
                Icon(painterResource(NectarIcons.Pref.Close), contentDescription = stringResource(R.string.settings_search_clear), modifier = Modifier.size(20.dp))
            }
        } else {
            Spacer(Modifier.size(8.dp))
        }
    }
}

@Composable
private fun SettingsCardScope.SearchResultRow(hit: SearchHit, query: String, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    val mark = if (graphite) {
        SpanStyle(textDecoration = TextDecoration.Underline)
    } else {
        SpanStyle(background = scheme.primary.copy(alpha = 0.24f))
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = ROW_MIN_HEIGHT)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 10.dp)
            .testTag("search-hit:${hit.row.key}"),
    ) {
        Column(Modifier.weight(1f)) {
            Text(marked(hit.title, query, mark), style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium))
            Text(hit.crumb, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        }
        Icon(painterResource(NectarIcons.Pref.Chevron), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(20.dp))
    }
}

/** [text] with every word of [query] in it marked, any case. */
internal fun marked(text: String, query: String, style: SpanStyle): AnnotatedString {
    val words = query.lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return AnnotatedString(text)
    val lower = text.lowercase()
    val marks = BooleanArray(text.length)
    words.forEach { word ->
        var at = lower.indexOf(word)
        while (at >= 0) {
            for (i in at until (at + word.length).coerceAtMost(text.length)) marks[i] = true
            at = lower.indexOf(word, at + word.length)
        }
    }
    return buildAnnotatedString {
        var i = 0
        while (i < text.length) {
            val on = marks[i]
            var j = i
            while (j < text.length && marks[j] == on) j++
            if (on) withStyle(style) { append(text.substring(i, j)) } else append(text.substring(i, j))
            i = j
        }
    }
}
