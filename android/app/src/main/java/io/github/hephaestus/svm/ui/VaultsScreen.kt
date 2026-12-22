package io.github.hephaestus.svm.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.VaultInfo

/** The vaults, and what can be done with each. */
@Composable
fun VaultsScreen(model: AppModel) {
    var adding by remember { mutableStateOf(false) }
    var chosen by remember { mutableStateOf<VaultInfo?>(null) }
    var renaming by remember { mutableStateOf<VaultInfo?>(null) }
    var deleting by remember { mutableStateOf<VaultInfo?>(null) }
    Scaffold(topBar = { TopBar(stringResource(R.string.vaults), model::back) }) { space ->
        Column(
            Modifier.inside(space).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                stringResource(R.string.vaults_text),
                Modifier.padding(horizontal = 4.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
            Section {
                for (vault in model.vaults) {
                    val count = model.countIn(vault.id)
                    val items = pluralStringResource(R.plurals.items_count, count, count)
                    ActionRow(
                        R.drawable.ic_lock,
                        vault.name,
                        Modifier.clickable(role = Role.Button) { chosen = vault },
                        if (vault.isDefault) stringResource(R.string.default_vault, items) else items,
                    ) { SvmIcon(R.drawable.ic_more) }
                }
            }
            SideButton(stringResource(R.string.new_vault), icon = R.drawable.ic_plus) { adding = true }
        }
    }
    chosen?.let { vault ->
        val act = { action: () -> Unit -> chosen = null; action() }
        Sheet(vault.name, { chosen = null }) {
            Section {
                LinkRow(R.drawable.ic_edit, stringResource(R.string.rename)) { act { renaming = vault } }
                if (!vault.isDefault) {
                    LinkRow(R.drawable.ic_check, stringResource(R.string.make_default), stringResource(R.string.make_default_text)) {
                        act { model.setDefaultVault(vault.id) }
                    }
                    LinkRow(R.drawable.ic_trash, stringResource(R.string.delete_vault), tint = MaterialTheme.colorScheme.error) { act { deleting = vault } }
                }
            }
            if (vault.isDefault && model.vaults.size > 1) {
                Text(
                    stringResource(R.string.default_vault_stays),
                    Modifier.padding(horizontal = 4.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
    if (adding) VaultNameDialog(model, null) { adding = false }
    renaming?.let { VaultNameDialog(model, it) { renaming = null } }
    deleting?.let { DeleteVaultDialog(model, it) { deleting = null } }
}

/** Names a new vault, or [vault] anew. */
@Composable
fun VaultNameDialog(model: AppModel, vault: VaultInfo?, onDismiss: () -> Unit) {
    var name by remember { mutableStateOf(vault?.name.orEmpty()) }
    var problem by remember { mutableStateOf<String?>(null) }
    // A sync would take two vaults of the same name for one and join them.
    val isTaken = model.vaults.any { it.id != vault?.id && it.name.trim().equals(name.trim(), ignoreCase = true) }
    FormDialog(
        stringResource(if (vault == null) R.string.new_vault else R.string.rename_vault),
        stringResource(if (vault == null) R.string.create else R.string.save),
        ready = name.isNotBlank() && !isTaken,
        busy = model.busy,
        onConfirm = {
            val end = { failed: String? -> if (failed == null) onDismiss() else problem = failed }
            if (vault == null) model.addVault(name.trim(), end) else model.renameVault(vault.id, name.trim(), end)
        },
        onDismiss = onDismiss,
    ) {
        if (vault == null) Text(stringResource(R.string.new_vault_text))
        Input(
            name,
            { name = it; problem = null },
            stringResource(R.string.vault_name),
            error = if (isTaken) stringResource(R.string.vault_name_taken) else problem,
            options = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        )
    }
}

/** Nothing brings the items back, so the name has to be typed, as on the desktop. */
@Composable
private fun DeleteVaultDialog(model: AppModel, vault: VaultInfo, onDismiss: () -> Unit) {
    var typed by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    val count = remember { model.countIn(vault.id) }
    FormDialog(
        stringResource(R.string.delete_vault_title, vault.name),
        stringResource(R.string.delete),
        ready = typed.trim() == vault.name.trim(),
        busy = model.busy,
        onConfirm = { model.deleteVault(vault.id) { if (it == null) onDismiss() else problem = it } },
        onDismiss = onDismiss,
        danger = true,
    ) {
        Text(pluralStringResource(R.plurals.delete_vault_text, count, count))
        Input(typed, { typed = it; problem = null }, stringResource(R.string.type_vault_name, vault.name), error = problem)
    }
}
