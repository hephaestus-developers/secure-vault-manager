package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.Field
import io.github.hephaestus.svm.FieldKind
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.OwnField
import io.github.hephaestus.svm.QrKind
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.expiryDigits
import io.github.hephaestus.svm.expiryOf
import java.util.UUID
import kotlin.math.roundToInt
import org.json.JSONObject
import uniffi.svm_mobile.TotpSetup
import uniffi.svm_mobile.generatePassword

/** What is being typed. The document itself changes only when it is saved. */
class Draft(val item: ItemDocument) {
    val values = mutableStateMapOf<String, String>()
    val own = mutableStateListOf<OwnField>().apply { addAll(item.ownFields) }
    private val ownBefore = own.toList()

    operator fun get(path: String) = values[path] ?: item[path]

    val isChanged get() = values.any { (path, value) -> value != item[path] } || own.toList() != ownBefore

    /** Takes the key of a scanned code, and its names where nothing is typed yet. */
    fun take(setup: TotpSetup) {
        val key = item.type.fields.first { it.kind == FieldKind.Totp }
        values[key.path] = setup.secret
        if (this["title"].isBlank()) values["title"] = setup.issuer.ifBlank { setup.account }
        if (item.type == ItemType.Login && this["username"].isBlank()) values["username"] = setup.account
    }

    fun applied(): ItemDocument {
        for ((path, value) in values) item[path] = value
        // Untouched fields keep every detail this app does not show.
        if (own.toList() != ownBefore) item.ownFields = own.filter { it.label.isNotBlank() || it.value.isNotEmpty() }
        return item
    }
}

@Composable
fun EditScreen(model: AppModel, screen: Screen.Edit) {
    // Kept here too: the model forgets it while this screen is still sliding away.
    var draft by remember { mutableStateOf(model.draft?.takeIf { it.first == screen }?.second) }
    LaunchedEffect(screen) {
        if (draft != null) return@LaunchedEffect
        val item = if (screen.id != null) {
            model.read { ItemDocument(it.itemJson(screen.id)) }
        } else {
            ItemDocument.new(screen.type, model.vaultId ?: model.vaults.firstOrNull { it.isDefault }?.id.orEmpty())
        }
        draft = item?.let(::Draft)
        model.draft = draft?.let { screen to it }
    }
    var leaving by remember { mutableStateOf(false) }
    val now = draft
    val leave = { if (now?.isChanged == true) leaving = true else model.back() }
    BackHandler(onBack = leave)
    Scaffold(topBar = {
        TopBar(stringResource(if (screen.id == null) screen.type.label else R.string.edit), leave) {
            Button(
                { now?.let { model.save(it.applied()) } },
                Modifier.padding(end = 12.dp),
                enabled = now != null && now["title"].isNotBlank() && !model.busy,
                shape = MaterialTheme.shapes.medium,
            ) { Text(stringResource(R.string.save)) }
        }
    }) { space ->
        if (now != null) {
            Column(
                Modifier.inside(space).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 32.dp),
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
    val context = LocalContext.current
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        ItemIcon(draft.item.type, draft["title"], 56.dp)
        Input(
            draft["title"],
            { draft.values["title"] = it },
            stringResource(R.string.title),
            Modifier.weight(1f),
            options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
        )
    }
    if (model.vaults.size > 1) VaultChoice(model, draft)
    val type = draft.item.type
    var all by rememberSaveable { mutableStateOf(false) }
    // What already holds something is never tucked away.
    val fields = remember(draft, all) { type.fields.filter { all || type.isBasic(it) || draft[it.path].isNotEmpty() } }
    var scanning by rememberSaveable { mutableStateOf(false) }
    for (field in fields) FieldInput(field, draft[field.path], onScan = { scanning = true }) { draft.values[field.path] = it }
    if (scanning) {
        ScanDialog(
            model,
            QrKind.Totp,
            onFound = { setup ->
                scanning = false
                draft.take(setup)
                val name = setup.issuer.ifBlank { setup.account }
                model.say(if (name.isBlank()) context.getString(R.string.scanned) else context.getString(R.string.scanned_of, name))
            },
            onDismiss = { scanning = false },
        )
    }
    if (fields.size < type.fields.size) SideButton(stringResource(R.string.more_fields), icon = R.drawable.ic_chevron) { all = true }
    Input(
        draft["notes"],
        { draft.values["notes"] = it },
        stringResource(R.string.notes),
        singleLine = false,
        minLines = if (draft.item.type == ItemType.Note) 8 else 3,
        options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    )
    val variables = draft.item.type == ItemType.Environment
    SectionTitle(stringResource(if (variables) R.string.variables else R.string.own_fields), Modifier.padding(top = 12.dp))
    draft.own.forEachIndexed { index, field ->
        OwnInput(field, { draft.own[index] = it }) { draft.own.removeAt(index) }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        for ((kind, label) in listOf("text" to R.string.add_text_field, "concealed" to R.string.add_secret_field)) {
            SideButton(stringResource(label), modifier = Modifier.weight(1f), icon = R.drawable.ic_plus) {
                draft.own.add(OwnField(UUID.randomUUID().toString(), "", "", kind, JSONObject()))
            }
        }
    }
}

@Composable
private fun VaultChoice(model: AppModel, draft: Draft) {
    var open by remember { mutableStateOf(false) }
    val vault = model.vaults.firstOrNull { it.id == draft["vaultId"] } ?: model.vaults.first()
    ChoiceField(stringResource(R.string.vault), vault.name) { open = true }
    if (open) {
        ChoiceSheet(stringResource(R.string.vaults), model.vaults, vault, { it.name }, { draft.values["vaultId"] = it.id }) { open = false }
    }
}

@Composable
private fun FieldInput(field: Field, value: String, onScan: () -> Unit, onChange: (String) -> Unit) {
    // What is typed in is the key the codes are made from, not a code.
    val label = stringResource(if (field.kind == FieldKind.Totp) R.string.one_time_key else field.label)
    if (field.isSecret || field.kind == FieldKind.Totp) {
        var generating by remember { mutableStateOf(false) }
        SecretInput(
            value,
            onChange,
            label,
            number = field.kind == FieldKind.SecretNumber,
            lines = field.kind == FieldKind.SecretLines,
            plainly = if (field.path == "cardNumber") CardNumber else VisualTransformation.None,
            action = {
                if (field.path.endsWith("assword")) IconAction(R.drawable.ic_dice, R.string.generate_password) { generating = true }
                if (field.kind == FieldKind.Totp) IconAction(R.drawable.ic_qr, R.string.scan_qr, onClick = onScan)
            },
        )
        if (generating) GeneratorSheet(onChange) { generating = false }
        return
    }
    val digits = if (field.isExpiry) expiryDigits(value) else null
    if (digits != null) {
        Input(
            digits,
            { typed -> onChange(expiryOf(typed.filter(Char::isDigit).take(6))) },
            label,
            transformation = Expiry,
            options = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Next),
        )
        return
    }
    var choosing by remember { mutableStateOf(false) }
    Input(
        value,
        onChange,
        label,
        singleLine = field.kind != FieldKind.Lines,
        options = KeyboardOptions(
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
        trailing = if (field.choices.isEmpty()) null else {
            { IconAction(R.drawable.ic_chevron, R.string.choose) { choosing = true } }
        },
    )
    if (choosing) ChoiceSheet(label, field.choices, value, { it }, onChange) { choosing = false }
}

private val Field.isExpiry get() = path == "cardExpiry" || path == "cardDetails.validFrom"

@Composable
private fun OwnInput(field: OwnField, onChange: (OwnField) -> Unit, onRemove: () -> Unit) = Section {
    Column(Modifier.tile().padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Input(field.label, { onChange(field.copy(label = it)) }, stringResource(R.string.field_name), Modifier.weight(1f))
            IconAction(R.drawable.ic_trash, R.string.remove_field, onClick = onRemove)
        }
        val change = { value: String -> onChange(field.copy(value = value)) }
        val list = field.json.optBoolean("isList")
        when {
            field.kind == "boolean" -> Switch(field.value == "true", { change(it.toString()) })
            field.kind == "concealed" -> SecretInput(field.value, change, stringResource(R.string.value), lines = list)
            else -> Input(field.value, change, stringResource(R.string.value), singleLine = !list)
        }
    }
}

@Composable
private fun GeneratorSheet(onUse: (String) -> Unit, onDismiss: () -> Unit) {
    var length by remember { mutableIntStateOf(20) }
    var digits by remember { mutableStateOf(true) }
    var symbols by remember { mutableStateOf(true) }
    var round by remember { mutableIntStateOf(0) }
    val password = remember(length, digits, symbols, round) { generatePassword(length.toUInt(), digits, symbols) }
    Sheet(
        stringResource(R.string.generate_password),
        onDismiss,
        footer = { BigButton(stringResource(R.string.use), enabled = true, busy = false) { onUse(password); onDismiss() } },
    ) {
        Section {
            Row(
                Modifier.fillMaxWidth().tile().heightIn(min = 104.dp).padding(start = 20.dp, end = 8.dp, top = 16.dp, bottom = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(coloured(password), Modifier.weight(1f), fontFamily = Mono, style = MaterialTheme.typography.titleLarge)
                IconAction(R.drawable.ic_refresh, R.string.another_one, MaterialTheme.colorScheme.primary) { round++ }
            }
            Column(Modifier.tile().padding(horizontal = 20.dp, vertical = 12.dp)) {
                Text(stringResource(R.string.length, length), fontWeight = FontWeight.Medium)
                Slider(length.toFloat(), { length = it.roundToInt() }, valueRange = 8f..64f)
            }
            Toggle(stringResource(R.string.digits), digits) { digits = it }
            Toggle(stringResource(R.string.symbols), symbols) { symbols = it }
        }
    }
}

@Composable
private fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .tile()
        .toggleable(checked, role = Role.Switch, onValueChange = onChange)
        .heightIn(min = 60.dp)
        .padding(horizontal = 20.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(label, Modifier.weight(1f), fontWeight = FontWeight.Medium)
    // The whole row takes the tap.
    Switch(checked, null)
}
