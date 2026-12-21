package io.github.hephaestus.svm.ui

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.SyncChange
import uniffi.svm_mobile.SyncChangeKind
import uniffi.svm_mobile.SyncChoice
import uniffi.svm_mobile.SyncPreview

private const val ANY_FILE = "application/octet-stream"

@Composable
fun SyncScreen(model: AppModel) {
    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) model.syncWith(uri, isNew = false)
    }
    val create = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(ANY_FILE)) { uri ->
        if (uri != null) model.syncWith(uri, isNew = true)
    }
    Scaffold(topBar = { TopBar(stringResource(R.string.sync), model::back) }) { space ->
        Column(
            Modifier.padding(space).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.sync_text), color = MaterialTheme.colorScheme.onSurfaceVariant)
            val location = model.syncLocation
            if (location != null) {
                Section {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(stringResource(R.string.last_synced, DateUtils.getRelativeTimeSpanString(location.syncedAt)))
                        BigButton(stringResource(R.string.sync_now), true, model.busy, onClick = model::syncAgain)
                        TextButton(model::forgetSync, Modifier.fillMaxWidth()) { Text(stringResource(R.string.forget_file)) }
                    }
                }
            }
            val pick = {
                model.session.expectResult()
                open.launch(arrayOf("*/*"))
            }
            if (location == null) {
                BigButton(stringResource(R.string.open_sync_file), true, model.busy, onClick = pick)
            } else {
                OutlinedButton(pick, Modifier.fillMaxWidth(), enabled = !model.busy) { Text(stringResource(R.string.open_other_file)) }
            }
            OutlinedButton(
                {
                    model.session.expectResult()
                    create.launch("svm_sync.svm")
                },
                Modifier.fillMaxWidth(),
                enabled = !model.busy,
            ) { Text(stringResource(R.string.create_sync_file)) }
            Notice(stringResource(R.string.sync_limits))
        }
    }
}

/** The password and review steps, over whichever screen is open. */
@Composable
fun SyncDialogs(model: AppModel) {
    val pending = model.pendingSync ?: return
    val dismiss = { model.pendingSync = null }
    val preview = pending.preview
    if (preview != null) {
        Review(preview, { model.applySync(pending, it) }, dismiss)
        return
    }
    val text = stringResource(if (pending.isNew) R.string.sync_new_password else R.string.sync_password)
    PasswordDialog(
        stringResource(R.string.sync),
        listOfNotNull(pending.problem, text).joinToString("\n\n"),
        pending.isNew,
        onConfirm = { model.previewSync(pending, it) },
        onDismiss = dismiss,
    )
}

@Composable
private fun Review(preview: SyncPreview, onApply: (Map<String, SyncChoice>) -> Unit, onDismiss: () -> Unit) {
    val choices = remember(preview) { mutableStateMapOf<String, SyncChoice>() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.review_sync)) },
        text = {
            Column(
                Modifier.heightIn(max = 440.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                for ((kind, title) in listOf(
                    SyncChangeKind.CONFLICT to R.string.sync_conflicts,
                    SyncChangeKind.DELETED to R.string.sync_deleted,
                    SyncChangeKind.UPDATED to R.string.sync_updated,
                    SyncChangeKind.ADDED to R.string.sync_added,
                )) {
                    val changes = preview.changes.filter { it.kind == kind }
                    if (changes.isEmpty()) continue
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(stringResource(title, changes.size), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
                        for (change in changes) {
                            Text(change.title.ifBlank { stringResource(R.string.untitled) })
                            if (kind == SyncChangeKind.CONFLICT) Conflict(change, choices[change.itemId] ?: SyncChoice.BOTH) { choices[change.itemId] = it }
                        }
                    }
                }
                Text(
                    if (preview.isSealed) stringResource(R.string.sync_sealed)
                    else stringResource(R.string.sync_outgoing, preview.outgoing.toInt()),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        },
        confirmButton = { TextButton({ onApply(choices.toMap()) }) { Text(stringResource(R.string.sync_apply)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun Conflict(change: SyncChange, chosen: SyncChoice, onChoose: (SyncChoice) -> Unit) {
    Text(
        stringResource(
            R.string.conflict_times,
            DateUtils.getRelativeTimeSpanString(change.mineAt),
            DateUtils.getRelativeTimeSpanString(change.theirsAt),
        ),
        style = MaterialTheme.typography.bodySmall,
    )
    for ((choice, label) in listOf(
        SyncChoice.BOTH to R.string.keep_both,
        SyncChoice.MINE to R.string.keep_mine,
        SyncChoice.THEIRS to R.string.keep_theirs,
    )) {
        Row(
            Modifier.fillMaxWidth().selectable(choice == chosen, role = Role.RadioButton) { onChoose(choice) }.heightIn(min = 48.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(choice == chosen, null)
            Text(stringResource(label))
        }
    }
}
