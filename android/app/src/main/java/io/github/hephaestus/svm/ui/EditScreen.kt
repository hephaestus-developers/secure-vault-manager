package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.Field
import io.github.hephaestus.svm.FieldKind
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.OwnField
import io.github.hephaestus.svm.R
import org.json.JSONObject
import uniffi.svm_mobile.generatePassword
import java.util.UUID

/** What is being typed. The document itself changes only when it is saved. */
class Draft(val item: ItemDocument) {
    val values = mutableStateMapOf<String, String>()
    val own = mutableStateListOf<OwnField>().apply { addAll(item.ownFields) }
    private val ownBefore = own.toList()

    operator fun get(path: String) = values[path] ?: item[path]

    val isChanged get() = values.any { (path, value) -> value != item[path] } || own.toList() != ownBefore

    fun applied(): ItemDocument {
        for ((path, value) in values) item[path] = value
        // Untouched fields keep every detail this app does not show.
        if (own.toList() != ownBefore) item.ownFields = own.filter { it.label.isNotBlank() || it.value.isNotEmpty() }
        return item
    }
}

@Composable
fun EditScreen(model: AppModel, screen: Screen.Edit) {
    var draft by remember { mutableStateOf<Draft?>(null) }
    LaunchedEffect(screen) {
        if (draft != null) return@LaunchedEffect
        val item = if (screen.id != null) {
            model.read { ItemDocument(it.itemJson(screen.id)) }
        } else {
            ItemDocument.new(screen.type, model.vaultId ?: model.vaults.firstOrNull { it.isDefault }?.id.orEmpty())
        }
        draft = item?.let(::Draft)
    }
    var leaving by remember { mutableStateOf(false) }
    val now = draft
    val leave = { if (now?.isChanged == true) leaving = true else model.back() }
    BackHandler(onBack = leave)
    Scaffold(topBar = {
        TopBar(stringResource(if (screen.id == null) screen.type.label else R.string.edit), leave) {
            TextButton({ now?.let { model.save(it.applied()) } }, enabled = now != null && now["title"].isNotBlank() && !model.busy) {
                Text(stringResource(R.string.save))
            }
        }
    }) { space ->
        if (now != null) {
            Column(
                Modifier.padding(space).imePadding().verticalScroll(rememberScrollState()).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) { Inputs(model, now) }
        }
    }
    if (leaving) {
        ConfirmDialog(
            stringResource(R.string.discard_title),
            stringResource(R.string.discard_text),
            stringResource(R.string.discard),
            danger = true,
            onConfirm = model::back,
            onDismiss = { leaving = false },
        )
    }
}

@Composable
private fun Inputs(model: AppModel, draft: Draft) {
    OutlinedTextField(
        draft["title"],
        { draft.values["title"] = it },
        Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.title)) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
    )
    if (model.vaults.size > 1) VaultChoice(model, draft)
    for (field in draft.item.type.fields) Input(field, draft[field.path]) { draft.values[field.path] = it }
    OutlinedTextField(
        draft["notes"],
        { draft.values["notes"] = it },
        Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.notes)) },
        minLines = if (draft.item.type == ItemType.Note) 8 else 3,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    )
    val variables = draft.item.type == ItemType.Environment
    Text(
        stringResource(if (variables) R.string.variables else R.string.own_fields),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    draft.own.forEachIndexed { index, field ->
        OwnInput(field, { draft.own[index] = it }) { draft.own.removeAt(index) }
    }
    Row {
        for ((kind, label) in listOf("text" to R.string.add_text_field, "concealed" to R.string.add_secret_field)) {
            TextButton({ draft.own.add(OwnField(UUID.randomUUID().toString(), "", "", kind, JSONObject())) }) { Text(stringResource(label)) }
        }
    }
}

@Composable
private fun VaultChoice(model: AppModel, draft: Draft) = Box {
    var open by remember { mutableStateOf(false) }
    TextButton({ open = true }) {
        val vault = model.vaults.firstOrNull { it.id == draft["vaultId"] } ?: model.vaults.first()
        Text(stringResource(R.string.in_vault, vault.name))
    }
    DropdownMenu(open, { open = false }) {
        for (vault in model.vaults) {
            DropdownMenuItem({ Text(vault.name) }, {
                open = false
                draft.values["vaultId"] = vault.id
            })
        }
    }
}

@Composable
private fun Input(field: Field, value: String, onChange: (String) -> Unit) {
    val label = stringResource(field.label)
    if (field.isSecret || field.kind == FieldKind.Totp) {
        var generating by remember { mutableStateOf(false) }
        SecretInput(
            value,
            onChange,
            label,
            number = field.kind == FieldKind.SecretNumber,
            lines = field.kind == FieldKind.SecretLines,
            action = {
                if (field.path.endsWith("assword")) IconAction(R.drawable.ic_dice, R.string.generate_password) { generating = true }
            },
        )
        if (generating) GeneratorDialog(onChange) { generating = false }
        return
    }
    var choosing by remember { mutableStateOf(false) }
    Box {
        OutlinedTextField(
            value,
            onChange,
            Modifier.fillMaxWidth(),
            label = { Text(label) },
            singleLine = field.kind != FieldKind.Lines,
            keyboardOptions = KeyboardOptions(
                autoCorrectEnabled = false,
                imeAction = if (field.kind == FieldKind.Lines) ImeAction.Default else ImeAction.Next,
                keyboardType = when (field.kind) {
                    FieldKind.Number -> KeyboardType.Number
                    FieldKind.Phone -> KeyboardType.Phone
                    FieldKind.Email -> KeyboardType.Email
                    FieldKind.Url -> KeyboardType.Uri
                    else -> KeyboardType.Text
                },
            ),
            trailingIcon = if (field.choices.isEmpty()) null else {
                { IconAction(R.drawable.ic_chevron, R.string.choose) { choosing = true } }
            },
        )
        DropdownMenu(choosing, { choosing = false }) {
            for (choice in field.choices) {
                DropdownMenuItem({ Text(choice) }, {
                    choosing = false
                    onChange(choice)
                })
            }
        }
    }
}

@Composable
private fun OwnInput(field: OwnField, onChange: (OwnField) -> Unit, onRemove: () -> Unit) = Section {
    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(
                field.label,
                { onChange(field.copy(label = it)) },
                Modifier.weight(1f),
                label = { Text(stringResource(R.string.field_name)) },
                singleLine = true,
            )
            IconAction(R.drawable.ic_trash, R.string.remove_field, onClick = onRemove)
        }
        val change = { value: String -> onChange(field.copy(value = value)) }
        val list = field.json.optBoolean("isList")
        when {
            field.kind == "boolean" -> Switch(field.value == "true", { change(it.toString()) })
            field.kind == "concealed" -> SecretInput(field.value, change, stringResource(R.string.value), lines = list)
            else -> OutlinedTextField(field.value, change, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.value)) }, singleLine = !list)
        }
    }
}

@Composable
private fun GeneratorDialog(onUse: (String) -> Unit, onDismiss: () -> Unit) {
    var length by remember { mutableIntStateOf(20) }
    var digits by remember { mutableStateOf(true) }
    var symbols by remember { mutableStateOf(true) }
    var round by remember { mutableIntStateOf(0) }
    val password = remember(length, digits, symbols, round) { generatePassword(length.toUInt(), digits, symbols) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.generate_password)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(password, Modifier.weight(1f), fontFamily = FontFamily.Monospace)
                    IconAction(R.drawable.ic_refresh, R.string.another_one) { round++ }
                }
                Text(stringResource(R.string.length, length))
                Slider(length.toFloat(), { length = it.toInt() }, valueRange = 8f..64f)
                Toggle(stringResource(R.string.digits), digits) { digits = it }
                Toggle(stringResource(R.string.symbols), symbols) { symbols = it }
            }
        },
        confirmButton = { TextButton({ onUse(password); onDismiss() }) { Text(stringResource(R.string.use)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
fun Toggle(label: String, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .toggleable(checked, enabled, Role.Switch, onValueChange = onChange)
        .heightIn(min = 48.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(label, Modifier.weight(1f))
    // The whole row takes the tap.
    Switch(checked, null, enabled = enabled)
}
