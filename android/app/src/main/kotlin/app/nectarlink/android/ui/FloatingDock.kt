// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NavTabIcon
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.GlassBackdrop
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.liquidGlass
import app.nectarlink.android.ui.theme.liquidGlassCard

@Composable
internal fun FloatingBottomPillDock(
    selectedTab: Tab,
    onSelectTab: (Tab) -> Unit,
    onlineCount: Int,
    pairedCount: Int,
    isGlass: Boolean,
    reducedMotion: Boolean,
    backdrop: GlassBackdrop? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val baseFill = if (isGlass) {
        scheme.surfaceContainerHighest.copy(alpha = 0.92f)
    } else {
        // Solid: the list scrolls under it, and text showed through.
        scheme.surfaceContainerHigh
    }
    // Hive AMOLED: the rim at full strength, or the dock melts into the black.
    val rimColor = if (isGlass || LocalHiveAmoled.current) scheme.outlineVariant else scheme.outlineVariant.copy(alpha = 0.45f)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .windowInsetsPadding(androidx.compose.foundation.layout.WindowInsets.navigationBars)
            .padding(horizontal = 24.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        androidx.compose.foundation.layout.Row(
            modifier = Modifier
                .selectableGroup()
                .then(
                    if (isGlass) {
                        // Content scrolling beneath bends at the rim (Android 13+); a light
                        // tint keeps the labels readable over anything.
                        Modifier.liquidGlass(
                            backdrop = backdrop,
                            enabled = true,
                            cornerRadius = 30.dp,
                            tint = scheme.surface.copy(alpha = if (dark) 0.42f else 0.50f),
                            fallbackColor = baseFill,
                            rimColor = androidx.compose.ui.graphics.Color.White,
                            dark = dark,
                        )
                    } else {
                        Modifier.liquidGlassCard(
                            cornerRadius = 30.dp,
                            isGlass = false,
                            baseColor = baseFill,
                            outlineColor = rimColor,
                        )
                    },
                )
                .padding(horizontal = 6.dp, vertical = 5.dp),
            horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloatingDockTabPill(
                selected = selectedTab == Tab.Home,
                onClick = { onSelectTab(Tab.Home) },
                iconRes = NectarIcons.forTab(NavTabIcon.Home, selected = selectedTab == Tab.Home),
                label = stringResource(R.string.home_title),
                statusDotColor = when {
                    onlineCount > 0 -> scheme.primary
                    pairedCount > 0 -> scheme.outline
                    else -> null
                },
                reducedMotion = reducedMotion,
            )
            FloatingDockTabPill(
                selected = selectedTab == Tab.Settings,
                onClick = { onSelectTab(Tab.Settings) },
                iconRes = NectarIcons.forTab(NavTabIcon.Settings, selected = selectedTab == Tab.Settings),
                label = stringResource(R.string.settings_title),
                statusDotColor = null,
                reducedMotion = reducedMotion,
            )
        }
    }
}

@Composable
private fun FloatingDockTabPill(
    selected: Boolean,
    onClick: () -> Unit,
    iconRes: Int,
    label: String,
    statusDotColor: androidx.compose.ui.graphics.Color?,
    reducedMotion: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val bgColorState = androidx.compose.animation.animateColorAsState(
        targetValue = if (selected) scheme.primaryContainer else androidx.compose.ui.graphics.Color.Transparent,
        animationSpec = if (reducedMotion) {
            androidx.compose.animation.core.snap()
        } else {
            tween(200, easing = FastOutSlowInEasing)
        },
        label = "pill_bg",
    )
    val contentColor = if (selected) scheme.onPrimaryContainer else scheme.onSurfaceVariant
    androidx.compose.foundation.layout.Row(
        modifier = Modifier
            .semantics {
                role = Role.Tab
                this.selected = selected
            }
            .drawWithCache {
                val r = 24.dp.toPx()
                val cr = androidx.compose.ui.geometry.CornerRadius(r, r)
                onDrawBehind {
                    val bg = bgColorState.value
                    if (bg.alpha > 0f) {
                        drawRoundRect(color = bg, cornerRadius = cr)
                    }
                }
            }
            .clickable(
                interactionSource = remember { androidx.compose.foundation.interaction.MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            )
            .padding(horizontal = 18.dp, vertical = 9.dp),
        horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painter = painterResource(iconRes),
            contentDescription = null,
            tint = contentColor,
            modifier = Modifier.size(NectarIconSize.Md),
        )
        Text(
            text = label,
            color = contentColor,
            style = MaterialTheme.typography.labelLarge,
        )
        if (statusDotColor != null) {
            androidx.compose.foundation.layout.Spacer(
                modifier = Modifier
                    .size(6.dp)
                    .drawBehind {
                        drawCircle(color = statusDotColor)
                    },
            )
        }
    }
}
