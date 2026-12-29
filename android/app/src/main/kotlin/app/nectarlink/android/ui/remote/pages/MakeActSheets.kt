// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button

/** Putting a combination together: what's held, and one key. */
@Composable
internal fun ColumnScope.CombinationSheet(pc: PcAbilities, names: ActNames, onUse: (Act) -> Unit) {
    var mods by remember { mutableStateOf(emptySet<Mod>()) }
    var key by remember { mutableStateOf("") }
    val chord = if (Keys.isKey(key)) Chord(key, mods) else null
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        SheetChoices(one = false) {
            for (mod in listOf(Mod.CTRL, Mod.ALT, Mod.SHIFT, Mod.WIN)) {
                SheetChoice(names.mod(mod), mod in mods, one = false) { mods = if (mod in mods) mods - mod else mods + mod }
            }
        }
        SheetField(
            value = key.takeIf { it.length == 1 }.orEmpty(),
            label = stringResource(R.string.pages_combination_key),
            // The last character typed is the key, so another one takes its place.
            onValue = { typed -> key = typed.trim().lowercase().lastOrNull()?.toString()?.takeIf(Keys::isKey).orEmpty() },
            onDone = {},
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 8.dp),
        )
        SheetChoices {
            for (name in Keys.named + if (pc.holds) Keys.newer else emptyList()) SheetChoice(names.key(name), key == name) { key = name }
        }
    }
    SheetNote(
        if (chord == null) stringResource(R.string.pages_combination_pick)
        else listOf(names.keys(chord), names.line(Act.Combo(chord))).filter { it.isNotEmpty() }.joinToString(". "),
    )
    UseButton(enabled = chord != null) { chord?.let { onUse(Act.Combo(it)) } }
}

/** Writing a text that a button types. */
@Composable
internal fun ColumnScope.TextSheet(onUse: (Act) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    OutlinedTextField(
        value = text,
        onValueChange = { text = it.take(ActLimits.TEXT) },
        placeholder = { Text(stringResource(R.string.pages_text_hint)) },
        minLines = 3,
        maxLines = 6,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
        modifier = Modifier.fillMaxWidth().weight(1f, fill = false),
    )
    if (text.trim().any { it == '\n' || it == '\r' }) SheetNote(stringResource(R.string.pages_text_enter))
    SheetNote(stringResource(R.string.pages_text_note))
    UseButton(enabled = text.isNotBlank()) { onUse(Act.Typed(text.trim())) }
}

/** Several steps, in turn. */
@Composable
internal fun ColumnScope.StepsSheet(sheet: EditSheet.Steps, state: PagesState, names: ActNames, onUse: (Act) -> Unit) {
    val steps = sheet.steps
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        if (steps.isEmpty()) SheetNote(stringResource(R.string.pages_several_note))
        steps.forEachIndexed { index, step ->
            SheetRow("${index + 1}. ${names.title(step)}", names.line(step)) {
                SheetAction(NectarIcons.Delete, stringResource(R.string.pages_step_remove, index + 1)) {
                    state.sheet = sheet.copy(steps = steps.filterIndexed { i, _ -> i != index })
                }
            }
        }
        if (steps.size < ActLimits.STEPS) {
            SheetRow(stringResource(R.string.pages_step_add), icon = NectarIcons.Add, onClick = { state.sheet = EditSheet.Pick(sheet.into, steps) })
        }
    }
    UseButton(enabled = steps.size > 1) { onUse(Act.Steps(steps)) }
}

/** A name for a button or a page, or none: then it goes by its own. */
@Composable
internal fun NameSheet(now: String, hint: String, label: Int, onSave: (String?) -> Unit) {
    var name by rememberSaveable { mutableStateOf(now) }
    val save = { onSave(name.trim().ifEmpty { null }) }
    SheetField(name, stringResource(label), onValue = { name = it.take(PagesJson.MOST_NAME) }, onDone = save, hint = hint)
    Button(onClick = save, modifier = Modifier.fillMaxWidth().padding(top = 8.dp).heightIn(min = 48.dp)) { Text(stringResource(R.string.chat_save)) }
}

@Composable
private fun UseButton(enabled: Boolean, onClick: () -> Unit) {
    Button(onClick = onClick, enabled = enabled, modifier = Modifier.fillMaxWidth().padding(top = 8.dp).heightIn(min = 48.dp)) {
        Text(stringResource(R.string.pages_use))
    }
}
