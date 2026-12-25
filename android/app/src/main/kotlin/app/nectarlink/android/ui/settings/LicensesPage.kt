// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.content.res.AssetManager
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.Link
import app.nectarlink.android.ui.SOURCE_ADDRESS
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.licenses.Notice
import app.nectarlink.android.ui.licenses.NoticePart
import app.nectarlink.android.ui.licenses.Notices
import app.nectarlink.android.ui.licenses.paragraphs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The widest the lists and texts get, as on every page of Settings. */
private val CONTENT_WIDTH = 720.dp

/** What the lists are called. NectarLink's own goes by its name, the same in every language. */
@StringRes
private fun partTitle(part: NoticePart): Int? = when (part) {
    NoticePart.APP -> null
    NoticePart.ASSET -> R.string.licenses_group_assets
    NoticePart.LIBRARY -> R.string.licenses_group_libraries
    NoticePart.CRATE -> R.string.licenses_group_crates
}

/** Reads something from the app's assets off the main thread: null until it's there. */
@Composable
private fun <T> fromAssets(vararg keys: Any?, read: (AssetManager) -> T): Result<T>? {
    val assets = LocalContext.current.assets
    val result by produceState<Result<T>?>(null, *keys) {
        value = withContext(Dispatchers.IO) { runCatching { read(assets) } }
    }
    return result
}

/**
 * Settings › Help and about › Licenses: NectarLink's own license and where its source is,
 * then everything the app is made with, each opening its license ([LicensePage]).
 */
@Composable
internal fun LicensesPage(bottomPadding: Dp, onBack: (() -> Unit)?, onOpen: (Notice) -> Unit) {
    val notices = fromAssets { Notices.load(it) }
    LazyPage(stringResource(R.string.licenses_title), bottomPadding, onBack, loaded = notices != null) {
        item(contentType = "intro") { AboutNectarLink() }
        val all = notices?.getOrNull()
        if (all == null) {
            item(contentType = "failed") { PageNote(stringResource(R.string.licenses_failed), Modifier.contentWidth().padding(top = 12.dp)) }
            return@LazyPage
        }
        NoticePart.entries.forEach { part ->
            val entries = all.of(part)
            if (entries.isEmpty()) return@forEach
            item(contentType = "label") {
                GroupLabel(partTitle(part)?.let { stringResource(it) } ?: "NectarLink", Modifier.contentWidth())
            }
            itemsIndexed(entries, contentType = { _, _ -> "notice" }) { i, notice ->
                NoticeRow(notice, line = i > 0) { onOpen(notice) }
            }
        }
    }
}

/** One license, in full: what it's for and its texts, read from left to right in every language. */
@Composable
internal fun LicensePage(page: SettingsPage.License, bottomPadding: Dp, onBack: (() -> Unit)?) {
    val read = fromAssets(page) { assets ->
        val notice = checkNotNull(Notices.load(assets).find(page.name, page.version)) { "no license for ${page.name}" }
        notice to Notices.texts(assets, notice).map(::paragraphs)
    }
    // A library's group is on the page itself: the bar has room for its name.
    LazyPage(page.name.substringAfterLast(':'), bottomPadding, onBack, loaded = read != null) {
        val shown = read?.getOrNull()
        if (shown == null) {
            item { PageNote(stringResource(R.string.licenses_failed), Modifier.contentWidth()) }
            return@LazyPage
        }
        val (notice, texts) = shown
        item(contentType = "about") { AboutNotice(notice) }
        texts.forEach { text ->
            item(contentType = "line") {
                HorizontalDivider(Modifier.contentWidth().padding(vertical = 12.dp), color = MaterialTheme.colorScheme.outlineVariant)
            }
            items(text, contentType = { "paragraph" }) { paragraph ->
                Text(
                    paragraph,
                    style = MaterialTheme.typography.bodyMedium.leftToRight(),
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.contentWidth().padding(horizontal = 4.dp, vertical = 5.dp),
                )
            }
        }
    }
}

private fun Modifier.contentWidth(): Modifier = widthIn(max = CONTENT_WIDTH).fillMaxWidth()

/** English text and addresses, whatever way the app reads. */
private fun TextStyle.leftToRight(): TextStyle = copy(textDirection = TextDirection.Ltr, textAlign = TextAlign.Left)

/**
 * A page of Settings whose rows are made as they scroll in. The list waits for [loaded], so
 * coming back to it finds the place it was left at.
 */
@Composable
private fun LazyPage(title: String, bottomPadding: Dp, onBack: (() -> Unit)?, loaded: Boolean, content: LazyListScope.() -> Unit) {
    val list = rememberLazyListState()
    val lifted by remember(list) { derivedStateOf { list.canScrollBackward } }
    Column(Modifier.fillMaxSize()) {
        SettingsTopBar(title = title, onBack = onBack, lifted = lifted)
        if (loaded) {
            LazyColumn(
                state = list,
                horizontalAlignment = Alignment.CenterHorizontally,
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = bottomPadding),
                modifier = Modifier.fillMaxWidth().weight(1f).testTag("licenses-list"),
                content = content,
            )
        }
    }
}

/** NectarLink's own license in a sentence, and where its source is. */
@Composable
private fun AboutNectarLink() {
    val context = LocalContext.current
    Column(Modifier.contentWidth()) {
        PageNote(stringResource(R.string.licenses_own))
        SettingsGroup(null) {
            val title = stringResource(R.string.licenses_source)
            // The Google Play build links neither the code nor its APKs, and says where it is.
            if (Link.REPO.url.isEmpty()) {
                InfoRow(key = "licenses.source", title = title, hint = SOURCE_ADDRESS)
            } else {
                LinkRow(key = "licenses.source", title = title, hint = SOURCE_ADDRESS) { Link.open(context, Link.REPO) }
            }
        }
    }
}

@Composable
private fun NoticeRow(notice: Notice, line: Boolean, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.contentWidth()) {
        if (line) HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = scheme.outlineVariant.copy(alpha = 0.6f))
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ROW_MIN_HEIGHT)
                .clickable(role = Role.Button, onClick = onClick)
                .padding(horizontal = 16.dp, vertical = 10.dp)
                .testTag("license:${notice.name}"),
        ) {
            Column(Modifier.weight(1f)) {
                Text(notice.name, style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium), color = scheme.onSurface)
                Text(
                    listOf(notice.version, notice.license).filter { it.isNotEmpty() }.joinToString(" · "),
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onSurfaceVariant,
                )
            }
            Icon(
                painterResource(NectarIcons.Pref.Chevron),
                contentDescription = null,
                tint = scheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

/** What a license page is about: the full name and version, the license, and the project's address as plain text. */
@Composable
private fun AboutNotice(notice: Notice) {
    val scheme = MaterialTheme.colorScheme
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Column(Modifier.contentWidth().padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                "${notice.name} ${notice.version}".trim(),
                style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium).leftToRight(),
                color = scheme.onSurface,
            )
            for (line in listOf(notice.license, notice.url).filter { it.isNotEmpty() }) {
                Text(line, style = MaterialTheme.typography.bodyMedium.leftToRight(), color = scheme.onSurfaceVariant)
            }
        }
    }
}
