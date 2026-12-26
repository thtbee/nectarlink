// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.kit.nectarCard
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import kotlin.math.roundToInt

/**
 * One step of the walkthrough: what it's about, and one card with what there is to do. Where the
 * card has several things one after another, [shown] says which: a new one starts at the card's top.
 */
@Composable
internal fun StepPage(
    title: String,
    subtitle: String,
    badge: @Composable () -> Unit = {},
    shown: Int = 0,
    content: @Composable ColumnScope.() -> Unit,
) {
    val scroll = rememberScrollState()
    val reducedMotion = LocalReducedMotion.current
    var cardTop by remember { mutableIntStateOf(0) }
    LaunchedEffect(shown) {
        if (scroll.value > cardTop) scroll.animateScrollTo(cardTop, Motion.orSnap(reducedMotion, Motion.standard()))
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .fadeWhereScrolled(scroll)
            .verticalScroll(scroll),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.align(Alignment.CenterVertically).padding(end = 12.dp).semantics { heading() },
            )
            Column(Modifier.align(Alignment.CenterVertically)) { badge() }
        }
        Text(
            text = subtitle,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .onPlaced { cardTop = it.positionInParent().y.roundToInt() }
                .nectarCard()
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            content = content,
        )
    }
}

/**
 * Content scrolled up fades out at the top edge instead of being cut through a line. As much
 * as it was scrolled, up to 20 dp: at the top nothing fades, the title is there in full.
 */
private fun Modifier.fadeWhereScrolled(scroll: ScrollState): Modifier = this
    .graphicsLayer {
        compositingStrategy = if (scroll.value > 0) CompositingStrategy.Offscreen else CompositingStrategy.Auto
    }
    .drawWithContent {
        drawContent()
        val fade = fadeHeight(scroll.value.toFloat(), 20.dp.toPx())
        if (fade > 0f) {
            drawRect(
                brush = Brush.verticalGradient(listOf(Color.Transparent, Color.Black), startY = 0f, endY = fade),
                blendMode = BlendMode.DstIn,
            )
        }
    }

/** How far down a page scrolled by [scrolled] fades. */
internal fun fadeHeight(scrolled: Float, most: Float): Float = scrolled.coerceIn(0f, most)

/** Where the picture of the steps goes. */
internal enum class StagePlace { TOP, BESIDE, NONE }

/**
 * The picture is over the step where the step still has room under it, beside it on a phone held
 * sideways, and gone in a small window. Large text needs the room for itself.
 */
internal fun stagePlace(width: Dp, height: Dp, fontScale: Float): StagePlace = when {
    height / fontScale.coerceAtLeast(1f) >= 560.dp -> StagePlace.TOP
    width > height && width >= 600.dp -> StagePlace.BESIDE
    else -> StagePlace.NONE
}
