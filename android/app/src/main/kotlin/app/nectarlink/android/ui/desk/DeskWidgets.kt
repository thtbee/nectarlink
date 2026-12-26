// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.text.format.DateFormat
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.core.Battery
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.delay

/** The time, as wide as the screen allows: tabular digits, a soft colon, a quiet AM/PM. Changed digits ease in. */
@Composable
internal fun DeskTime(
    minute: Long,
    size: Dp,
    face: DeskStyle.Face,
    h12: Boolean,
    seconds: Boolean,
    stacked: Boolean,
    night: Boolean,
) {
    val look = LocalDeskLook.current
    val reduced = LocalReducedMotion.current
    val locale = LocalLocale.current.platformLocale
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var second by remember { mutableLongStateOf(System.currentTimeMillis() / 1_000L) }
    if (seconds) {
        LaunchedEffect(lifecycle) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    val now = System.currentTimeMillis()
                    second = now / 1_000L
                    delay((1_000L - now % 1_000L).coerceIn(100L, 1_000L))
                }
            }
        }
    }
    // The formats keep the zone they were made in; the phone may have travelled since.
    val zone = TimeZone.getDefault().id
    val formats = remember(locale, h12, zone) { TimeFormats(locale, h12) }
    val at = Date(minute * 60_000L)
    val ink by animateFloatAsState(if (night) 0.42f else 1f, tween(1_400), label = "clockInk")
    val color = MaterialTheme.colorScheme.onSurface.copy(alpha = ink).compositeOver(Color.Black)
    val fontSize = with(LocalDensity.current) { size.toSp() }
    val digits = TextStyle(
        fontFamily = look.fonts.of(face),
        fontWeight = if (face == DeskStyle.Face.Sans) FontWeight.Light else FontWeight.Normal,
        fontSize = fontSize,
        lineHeight = fontSize * if (face == DeskStyle.Face.Serif) 0.86f else 0.92f,
        letterSpacing = when (face) {
            DeskStyle.Face.Sans -> (-0.035).em
            DeskStyle.Face.Mono -> (-0.06).em
            DeskStyle.Face.Serif -> (-0.02).em
        },
        fontFeatureSettings = "tnum",
        color = color,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
        lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.Both),
    )
    val small = look.words.copy(
        fontFamily = look.fonts.sans,
        fontWeight = FontWeight.Medium,
        fontSize = fontSize * 0.22f,
        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = if (night) 0.35f else 0.7f),
        letterSpacing = 0.02.em,
    )
    val amPm = if (h12) formats.amPm.format(at) else ""
    val secondsText = if (seconds) formats.seconds.format(Date(second * 1_000L)) else null
    val spoken = formats.spoken.format(at)
    Box(Modifier.clearAndSetSemantics { contentDescription = spoken }) {
        if (stacked) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Digits(formats.hours.format(at), digits, reduced)
                Digits(formats.minutes.format(at), digits, reduced)
                if (amPm.isNotEmpty()) {
                    Text(
                        amPm,
                        style = small.copy(textDirection = TextDirection.Content),
                        modifier = Modifier.padding(top = 6.dp),
                    )
                }
            }
        } else {
            DeskWideTime(
                time = formats.time.format(at),
                amPm = amPm,
                amPmFirst = formats.amPmFirst,
                seconds = secondsText,
                digitsStyle = digits,
                smallStyle = small,
                smallBottomPadding = size * 0.12f,
                reduced = reduced,
            )
        }
    }
}

/**
 * Wide-mode clock line: keeps hours, minutes, and seconds left-to-right even in
 * RTL locales (#1600), while letting AM/PM keep its own text direction.
 */
@Composable
internal fun DeskWideTime(
    time: String,
    amPm: String,
    amPmFirst: Boolean,
    seconds: String?,
    digitsStyle: TextStyle,
    smallStyle: TextStyle,
    smallBottomPadding: Dp,
    reduced: Boolean,
) {
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row(verticalAlignment = Alignment.Bottom) {
            if (amPm.isNotEmpty() && amPmFirst) {
                Text(
                    amPm,
                    style = smallStyle.copy(textDirection = TextDirection.Content),
                    modifier = Modifier.padding(end = 8.dp, bottom = smallBottomPadding),
                )
            }
            Digits(time, digitsStyle, reduced)
            if (amPm.isNotEmpty() && !amPmFirst) {
                Text(
                    amPm,
                    style = smallStyle.copy(textDirection = TextDirection.Content),
                    modifier = Modifier.padding(start = 8.dp, bottom = smallBottomPadding),
                )
            }
            if (seconds != null) {
                Text(
                    deskDigitChars(seconds),
                    style = smallStyle.copy(fontFeatureSettings = "tnum"),
                    modifier = Modifier.padding(start = 8.dp, bottom = smallBottomPadding),
                )
            }
        }
    }
}

/** As transparent as [alpha] says, read while drawing: a fade over a second doesn't compose each frame. */
internal fun Modifier.fades(alpha: State<Float>): Modifier = graphicsLayer { this.alpha = alpha.value }

/** Strips invisible BiDi control marks so digit rows never create empty slots or miss leading `a`. */
internal fun deskDigitChars(text: String): String = text.replace(BIDI_CONTROLS, "")

private val BIDI_CONTROLS = Regex("[\\u061C\\u200E\\u200F\\u202A-\\u202E\\u2066-\\u2069]")

/** Each character on its own, so only a digit that changes eases in. */
@Composable
internal fun Digits(text: String, style: TextStyle, reduced: Boolean) {
    // Clock digits always read left-to-right (hours then minutes), even in RTL locales (#1600).
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row {
            deskDigitChars(text).forEachIndexed { index, char ->
                key(index) {
                    AnimatedContent(
                        targetState = char,
                        transitionSpec = {
                            if (reduced) {
                                fadeIn(tween(120)) togetherWith fadeOut(tween(120))
                            } else {
                                (fadeIn(tween(500)) + slideInVertically(tween(500)) { it / 16 }) togetherWith fadeOut(tween(200))
                            }
                        },
                        label = "digit",
                    ) { c ->
                        val colon = !c.isLetterOrDigit()
                        Text(
                            c.toString(),
                            style = style,
                            modifier = if (colon) Modifier.alpha(0.62f) else Modifier,
                        )
                    }
                }
            }
        }
    }
}

/** The patterns for the time in [locale]: the system's 12 or 24 hours, AM/PM apart so it can be small. */
internal class TimeFormats(locale: Locale, h12: Boolean) {
    private val best = DateFormat.getBestDateTimePattern(locale, if (h12) "hmm" else "Hmm")
    private val clean = deskDigitChars(best)
    val amPmFirst = h12 && clean.trimStart().startsWith("a")
    val time = SimpleDateFormat(clean.replace(Regex("\\s*a\\s*"), " ").trim(), locale)
    val hours = SimpleDateFormat(if (h12) "h" else "HH", locale)
    val minutes = SimpleDateFormat("mm", locale)
    val seconds = SimpleDateFormat("ss", locale)
    val amPm = SimpleDateFormat("a", locale)
    val spoken = SimpleDateFormat(best, locale)
}

@Composable
internal fun DeskDate(minute: Long, night: Boolean, modifier: Modifier = Modifier) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val zone = TimeZone.getDefault().id
    val format = remember(locale, zone) { SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "EEEMMMd"), locale) }
    val text = remember(minute, format) { format.format(Date(minute * 60_000L)) }
    val alpha = animateFloatAsState(if (night) 0.45f else 0.8f, tween(1_400), label = "dateAlpha")
    Text(
        look.caps(text, locale),
        style = if (look.graphite) {
            look.words.copy(
                fontFamily = look.fonts.mono,
                fontSize = 12.sp,
                letterSpacing = 0.14.em,
                textDirection = TextDirection.Content,
            )
        } else {
            look.words.copy(
                fontFamily = look.fonts.sans,
                fontSize = 17.sp,
                fontWeight = FontWeight.Medium,
                textDirection = TextDirection.Content,
            )
        },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        modifier = modifier.fades(alpha),
    )
}

/** One quiet line: the phone's battery (to its limit, or Android's time to full) and the PC. Never a ping time. */
@Composable
internal fun DeskStatus(
    device: Device,
    battery: Battery?,
    limits: BatteryLimits,
    reached: BatteryLimits.Reached?,
    night: Boolean,
) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    val alpha = animateFloatAsState(if (night) 0.45f else 1f, tween(1_400), label = "statusAlpha")
    val text = look.label(15.sp, FontWeight.Medium).copy(fontFeatureSettings = "tnum")
    val strong = text.copy(fontWeight = if (look.graphite) FontWeight.Bold else FontWeight.SemiBold, color = colors.onSurface)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier.fades(alpha),
    ) {
        if (battery != null) {
            val level = battery.level.toInt()
            val charging = battery.charging || battery.plugged != null
            val tone = when (reached) {
                BatteryLimits.Reached.Unplug -> colors.primary
                BatteryLimits.Reached.PlugIn -> look.warning
                BatteryLimits.Reached.Critical -> colors.error
                null -> null
            }
            val soft = when {
                !battery.charging || reached != null -> null
                else -> limits.unplugAt?.let { stringResource(R.string.desk_to_limit, it) }
                    ?: battery.fullIn?.toInt()?.let { fullIn(it) }
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    painterResource(if (charging) NectarIcons.Bolt else NectarIcons.BatteryFull),
                    contentDescription = null,
                    tint = tone ?: if (charging) colors.primary else colors.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
                Text(stringResource(R.string.desk_level, level), style = strong.copy(color = tone ?: colors.onSurface))
                if (soft != null) {
                    Text(look.caps(soft, locale), style = text, color = colors.onSurfaceVariant.copy(alpha = 0.75f), maxLines = 1)
                }
            }
            Box(Modifier.size(3.dp).clip(CircleShape).background(colors.onSurfaceVariant.copy(alpha = 0.5f)))
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            modifier = Modifier.weight(1f, fill = false),
        ) {
            Box(
                Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(if (device.online) colors.primary else colors.outline.copy(alpha = 0.55f)),
            )
            Text(
                look.caps(device.name, locale),
                style = text,
                color = colors.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            val after = if (device.online) {
                device.battery?.let { stringResource(R.string.desk_level, it.level.toInt()) }
            } else {
                stringResource(R.string.home_device_status_offline)
            }
            if (after != null) {
                Text(look.caps(after, locale), style = text, color = colors.onSurfaceVariant.copy(alpha = 0.75f), maxLines = 1)
            }
        }
    }
}

@Composable
private fun fullIn(minutes: Int): String = when {
    minutes < 60 -> stringResource(R.string.desk_full_in_minutes, minutes)
    minutes % 60 == 0 -> stringResource(R.string.desk_full_in_hours, minutes / 60)
    else -> stringResource(R.string.desk_full_in_hours_minutes, minutes / 60, minutes % 60)
}

/**
 * The limit alert: one calm pill, never a dialog, toned by meaning. At the upper limit
 * it's done (the theme's own container color); the lower limit is a warning, and 10%
 * and under an error. Never green. A tap puts it away until the battery moves on.
 */
@Composable
internal fun LimitPill(reached: BatteryLimits.Reached, level: Int, night: Boolean, onDismiss: () -> Unit) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    val (ink, fill) = when (reached) {
        BatteryLimits.Reached.Unplug ->
            if (look.graphite) colors.onSurface to Color.Transparent else colors.onPrimaryContainer to colors.primaryContainer
        BatteryLimits.Reached.PlugIn -> look.warning to look.warning.copy(alpha = 0.18f).compositeOver(Color.Black)
        BatteryLimits.Reached.Critical -> colors.error to colors.error.copy(alpha = 0.16f).compositeOver(Color.Black)
    }
    val label = stringResource(if (reached == BatteryLimits.Reached.Unplug) R.string.desk_alert_unplug else R.string.desk_alert_plug_in)
    val dismiss = stringResource(R.string.action_dismiss)
    val described = stringResource(R.string.desk_alert_description, label, level)
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp)
    val alpha = animateFloatAsState(if (night) 0.5f else 1f, tween(1_400), label = "pillAlpha")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .fades(alpha)
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(if (look.graphite) Color.Transparent else fill)
            .then(if (look.graphite) Modifier.border(1.dp, ink, shape) else Modifier)
            .clickable(onClickLabel = dismiss, role = Role.Button, onClick = onDismiss)
            .clearAndSetSemantics {
                contentDescription = described
                role = Role.Button
                onClick(label = dismiss) {
                    onDismiss()
                    true
                }
            }
            .padding(horizontal = 14.dp),
    ) {
        Icon(
            painterResource(if (reached == BatteryLimits.Reached.Unplug) NectarIcons.Power else NectarIcons.Bolt),
            contentDescription = null,
            tint = ink,
            modifier = Modifier.size(20.dp),
        )
        val style = look.label(15.sp).copy(color = ink)
        Text(look.caps(label, locale), style = style, maxLines = 1)
        Box(Modifier.size(3.dp).clip(CircleShape).background(ink.copy(alpha = 0.5f)))
        Text(
            stringResource(R.string.desk_level, level),
            style = style.copy(fontWeight = FontWeight.Bold, fontFeatureSettings = "tnum"),
            maxLines = 1,
        )
        Icon(
            painterResource(NectarIcons.Close),
            contentDescription = null,
            tint = ink.copy(alpha = 0.65f),
            modifier = Modifier.padding(start = 4.dp).size(16.dp),
        )
    }
}

/** What the PC plays, at rest: art, title, artist. No buttons; a tap brings up the tray. */
@Composable
internal fun NowPlayingStrip(
    title: String,
    subtitle: String,
    artwork: android.graphics.Bitmap?,
    playing: Boolean,
    landscape: Boolean,
    night: Boolean,
    onClick: () -> Unit,
    enabled: Boolean,
    modifier: Modifier = Modifier,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val artSize = if (landscape) 96.dp else 44.dp
    val content: @Composable RowScope.() -> Unit = {
        if (!night) DeskArt(artwork, artSize)
        Column(Modifier.weight(1f, fill = false)) {
            Text(
                title,
                style = if (look.graphite) {
                    look.words.copy(fontFamily = look.fonts.serif, fontSize = if (landscape) 21.sp else 18.sp)
                } else {
                    look.words.copy(fontFamily = look.fonts.sans, fontWeight = FontWeight.SemiBold, fontSize = if (landscape) 18.sp else 15.sp)
                },
                color = colors.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle.isNotBlank()) {
                Text(
                    subtitle,
                    style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.5.sp),
                    color = colors.onSurfaceVariant.copy(alpha = 0.8f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (!playing) {
            Icon(
                painterResource(NectarIcons.Pause),
                contentDescription = null,
                tint = colors.onSurfaceVariant.copy(alpha = 0.7f),
                modifier = Modifier.size(18.dp),
            )
        }
    }
    val tap = Modifier.clickable(
        enabled = enabled,
        interactionSource = remember { MutableInteractionSource() },
        indication = null,
        onClickLabel = stringResource(R.string.desk_show_controls),
        onClick = onClick,
    )
    if (landscape) {
        Column(verticalArrangement = Arrangement.spacedBy(14.dp), modifier = modifier.then(tap)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
        }
    } else {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = modifier.heightIn(min = 48.dp).then(tap),
            content = content,
        )
    }
}

/** The song's art, or a soft tile with a note when there's none. */
@Composable
internal fun DeskArt(artwork: android.graphics.Bitmap?, size: Dp) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(size * 0.22f)
    val bitmap = remember(artwork) { artwork?.asImageBitmap() }
    if (bitmap != null) {
        Image(
            bitmap = bitmap,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(size).clip(shape),
        )
    } else {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .size(size)
                .clip(shape)
                .background(
                    if (look.graphite) {
                        Brush.verticalGradient(listOf(colors.surfaceContainerHighest, colors.surfaceContainerHighest))
                    } else {
                        Brush.radialGradient(
                            listOf(
                                colors.primary.copy(alpha = 0.55f).compositeOver(Color(0xFF2A2A2A)),
                                colors.primary.copy(alpha = 0.10f).compositeOver(Color(0xFF0B0B0B)),
                            ),
                        )
                    },
                ),
        ) {
            Icon(
                painterResource(NectarIcons.Music),
                contentDescription = null,
                tint = if (look.graphite) colors.onSurfaceVariant else colors.onPrimaryContainer.copy(alpha = 0.8f),
                modifier = Modifier.size(if (size > 60.dp) 32.dp else 24.dp),
            )
        }
    }
}
