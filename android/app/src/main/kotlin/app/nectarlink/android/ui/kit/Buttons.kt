// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.kit

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ButtonColors
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp
import androidx.compose.material3.Button as MaterialButton
import androidx.compose.material3.FilledTonalButton as MaterialTonalButton
import androidx.compose.material3.OutlinedButton as MaterialOutlinedButton
import androidx.compose.material3.TextButton as MaterialTextButton

// Material's buttons with the look's shape, taken by their own names: a screen that imports
// these instead of Material's gets them. One that can't be used now is an outline without a
// fill, so it never stands out more than the ones that work.

/** The border of a button that can't be used now. */
@Composable
internal fun unavailableBorder(): BorderStroke = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant)

@Composable
private fun filled(container: Color, content: Color): ButtonColors = ButtonDefaults.buttonColors(
    containerColor = container,
    contentColor = content,
    disabledContainerColor = Color.Transparent,
    disabledContentColor = MaterialTheme.colorScheme.onSurface.copy(alpha = UNAVAILABLE_ALPHA),
)

@Composable
fun Button(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shape: Shape = buttonShape(),
    colors: ButtonColors = filled(MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.onPrimary),
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) = MaterialButton(
    onClick = onClick,
    modifier = modifier,
    enabled = enabled,
    shape = shape,
    colors = colors,
    border = if (enabled) null else unavailableBorder(),
    contentPadding = contentPadding,
    content = content,
)

@Composable
fun FilledTonalButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    shape: Shape = buttonShape(),
    colors: ButtonColors = filled(tileColor(), onTileColor()),
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) = MaterialTonalButton(
    onClick = onClick,
    modifier = modifier,
    enabled = enabled,
    shape = shape,
    colors = colors,
    border = if (enabled) cardBorder() else unavailableBorder(),
    contentPadding = contentPadding,
    content = content,
)

@Composable
fun OutlinedButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    colors: ButtonColors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
    border: BorderStroke = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
    contentPadding: PaddingValues = ButtonDefaults.ContentPadding,
    content: @Composable RowScope.() -> Unit,
) = MaterialOutlinedButton(
    onClick = onClick,
    modifier = modifier,
    enabled = enabled,
    shape = buttonShape(),
    colors = colors,
    border = if (enabled) border else unavailableBorder(),
    contentPadding = contentPadding,
    content = content,
)

@Composable
fun TextButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    colors: ButtonColors = ButtonDefaults.textButtonColors(),
    contentPadding: PaddingValues = ButtonDefaults.TextButtonContentPadding,
    content: @Composable RowScope.() -> Unit,
) = MaterialTextButton(
    onClick = onClick,
    modifier = modifier,
    enabled = enabled,
    shape = buttonShape(),
    colors = colors,
    contentPadding = contentPadding,
    content = content,
)

/** [unavailableBorder] for a control that takes no border of its own. */
@Composable
fun Modifier.unavailableOutline(): Modifier = border(unavailableBorder(), RoundedCornerShape(tileRadius()))
