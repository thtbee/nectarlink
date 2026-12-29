// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.home.ButtonLabel
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.UNAVAILABLE_ALPHA
import app.nectarlink.android.ui.kit.buttonShape

/** A button as it shows now. */
internal data class ButtonFace(
    val label: String,
    /** The whole name, for TalkBack; with the reason when the PC can't do it. */
    val description: String,
    val look: ButtonLook,
    val icon: Int = 0,
    val iconOnly: Boolean = false,
    /** It's on or down; null for one that's never either. */
    val on: Boolean? = null,
    /** The PC can't do it: faint, and a tap says why. */
    val faint: Boolean = false,
    /** Ctrl and the like, which have a colour of their own. */
    val waits: Boolean = false,
    /** On a page as it came: its label as it always was, never smaller. */
    val asItCame: Boolean = false,
)

/** One button of a page, in the look of what it does. [size] is its row's. */
@Composable
internal fun PageButtonView(face: ButtonFace, touch: ButtonTouch, size: RowSize, modifier: Modifier = Modifier) {
    val touchable = rememberTouchable(touch)
    // The finger is followed here, whichever look is drawn in it: one that goes takes its finger along,
    // and a button that's held gets another look as it goes down.
    Box(modifier.then(touchable.modifier), propagateMinConstraints = true) { ButtonInItsLook(face, touchable.onClick, size) }
}

@Composable
private fun ButtonInItsLook(face: ButtonFace, tap: () -> Unit, size: RowSize) {
    if (face.faint) {
        KeyFace(face, tap, border = MaterialTheme.colorScheme.outlineVariant, color = Color.Transparent, alpha = UNAVAILABLE_ALPHA)
        return
    }
    val named = Modifier.semantics {
        if (face.description != face.label) contentDescription = face.description
        face.on?.let { selected = it }
    }
    val scheme = MaterialTheme.colorScheme
    when {
        face.look == ButtonLook.KEY -> KeyFace(
            face,
            tap,
            border = if (face.on == true) scheme.primary else scheme.outlineVariant,
            color = when {
                face.on == true -> scheme.secondaryContainer
                face.waits -> scheme.surfaceContainer
                else -> scheme.surface
            },
        )
        face.on == true || face.look == ButtonLook.PRIMARY -> Button(
            onClick = tap,
            shape = shapeFor(size),
            contentPadding = paddingFor(size, 8.dp),
            modifier = named,
        ) { WordLabel(face, size) }
        face.look == ButtonLook.TONAL -> FilledTonalButton(
            onClick = tap,
            shape = shapeFor(size),
            contentPadding = paddingFor(size, 6.dp),
            modifier = named,
        ) { WordLabel(face, size) }
        else -> OutlinedButton(
            onClick = tap,
            contentPadding = paddingFor(size, 6.dp),
            modifier = named,
        ) { WordLabel(face, size) }
    }
}

/** The big ones, such as Next slide, have the corners of a card. */
@Composable
private fun shapeFor(size: RowSize): Shape =
    if (size == RowSize.BIG || size == RowSize.TALL) MaterialTheme.shapes.extraLarge else buttonShape()

private fun paddingFor(size: RowSize, sides: Dp): PaddingValues =
    if (size == RowSize.BIG || size == RowSize.TALL) ButtonDefaults.ContentPadding else PaddingValues(horizontal = sides, vertical = 6.dp)

/** The word on one of the mouse's or the slides' buttons. */
@Composable
private fun WordLabel(face: ButtonFace, size: RowSize) {
    when (size) {
        RowSize.TALL -> Text(face.label, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        RowSize.BIG -> Text(face.label, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        else -> {
            if (face.icon != 0 && face.look == ButtonLook.OUTLINED) {
                Icon(painterResource(face.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
                Spacer(Modifier.width(6.dp))
            }
            ButtonLabel(face.label)
        }
    }
}

/** A key, as on a keyboard. */
@Composable
private fun KeyFace(face: ButtonFace, onTap: () -> Unit, border: Color, color: Color, alpha: Float = 1f) {
    val scheme = MaterialTheme.colorScheme
    val on = face.on
    Surface(
        shape = MaterialTheme.shapes.small,
        color = color,
        contentColor = (if (on == true) scheme.onSecondaryContainer else scheme.onSurface).copy(alpha = alpha),
        border = BorderStroke(1.dp, border),
        modifier = Modifier
            .semantics(mergeDescendants = true) {
                role = if (on != null) Role.Switch else Role.Button
                if (on != null) selected = on
                contentDescription = face.description
            }
            .clickable(role = if (on != null) null else Role.Button, onClick = onTap),
    ) {
        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = if (face.waits) 4.dp else 2.dp)) {
            when {
                face.iconOnly -> Icon(painterResource(face.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
                face.asItCame -> Text(face.label, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                else -> KeyLabel(face.label)
            }
        }
    }
}

/** A word stays whole on one line and gets smaller to fit; several words take two lines. */
@Composable
internal fun KeyLabel(text: String) {
    val several = text.trim().any { it == ' ' || it == '+' }
    Text(
        // A combination may break after each plus.
        text.replace("+", "+\u200B"),
        style = MaterialTheme.typography.labelMedium,
        textAlign = TextAlign.Center,
        maxLines = if (several) 2 else 1,
        softWrap = several,
        overflow = TextOverflow.Ellipsis,
        autoSize = TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = MaterialTheme.typography.labelMedium.fontSize, stepSize = 0.5.sp),
    )
}
