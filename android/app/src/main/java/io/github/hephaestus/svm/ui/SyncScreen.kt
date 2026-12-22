package io.github.hephaestus.svm.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import io.github.hephaestus.svm.ComputerSync
import io.github.hephaestus.svm.QrKind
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
    val pick = {
        model.session.expectResult()
        open.launch(arrayOf("*/*"))
    }
    val location = model.syncLocation
    var scanning by rememberSaveable { mutableStateOf(false) }
    if (scanning) {
        ScanDialog(
            model,
            QrKind.Computer,
            onFound = { ticket ->
                scanning = false
                model.syncWithComputer(ticket)
            },
            onDismiss = { scanning = false },
        )
    }
    MainScreen(model, topBar = { TopBar(stringResource(R.string.sync)) }) { space ->
        Column(
            Modifier.padding(space).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            Section {
                Column(
                    Modifier.fillMaxWidth().tile().padding(horizontal = 20.dp, vertical = 28.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Devices()
                    Text(
                        stringResource(R.string.sync_with_computer),
                        Modifier.padding(top = 14.dp),
                        style = MaterialTheme.typography.titleLarge,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        stringResource(R.string.computer_sync_text),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                        textAlign = TextAlign.Center,
                    )
                    BigButton(stringResource(R.string.scan_computer), !model.busy, false, Modifier.padding(top = 12.dp)) { scanning = true }
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Section(stringResource(R.string.sync_file)) {
                    if (location != null) {
                        LinkRow(
                            R.drawable.ic_refresh,
                            stringResource(R.string.sync_now),
                            stringResource(R.string.last_synced, ago(location.syncedAt)),
                            !model.busy,
                            onClick = model::syncAgain,
                        )
                    }
                    LinkRow(
                        R.drawable.ic_file,
                        stringResource(if (location == null) R.string.open_sync_file else R.string.open_other_file),
                        stringResource(R.string.open_sync_file_text),
                        !model.busy,
                        onClick = pick,
                    )
                    LinkRow(R.drawable.ic_file_plus, stringResource(R.string.create_sync_file), stringResource(R.string.create_sync_file_text), !model.busy) {
                        model.session.expectResult()
                        create.launch("svm_sync.svm")
                    }
                    if (location != null) {
                        LinkRow(
                            R.drawable.ic_unlink,
                            stringResource(R.string.forget_file),
                            stringResource(R.string.forget_file_text),
                            !model.busy,
                            MaterialTheme.colorScheme.onSurfaceVariant,
                            model::forgetSync,
                        )
                    }
                }
                if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
                Text(
                    stringResource(R.string.sync_text),
                    Modifier.padding(horizontal = 4.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            Notice(stringResource(R.string.sync_limits))
        }
    }
}

/** This phone and the computer, with nobody in between. */
@Composable
private fun Devices() = Row(verticalAlignment = Alignment.CenterVertically) {
    val color = MaterialTheme.colorScheme.primary
    Badge(R.drawable.ic_phone, color, 56.dp)
    Link(color)
    Badge(R.drawable.ic_lock, color, 40.dp)
    Link(color)
    Badge(R.drawable.ic_computer, color, 56.dp)
}

@Composable
private fun Link(color: Color) = Canvas(Modifier.size(40.dp, 2.dp)) {
    drawLine(color.copy(alpha = 0.5f), Offset(0f, center.y), Offset(size.width, center.y), 2.dp.toPx(), StrokeCap.Round)
}

/** The password and review steps, over whichever screen is open. */
@Composable
fun SyncDialogs(model: AppModel) {
    model.computerSync?.let { ComputerDialog(model, it) }
    val pending = model.pendingSync ?: return
    val dismiss = { model.pendingSync = null }
    val preview = pending.preview
    if (preview != null) {
        Review(preview, R.string.sync_outgoing, { model.applySync(pending, it) }, dismiss)
        return
    }
    val text = stringResource(if (pending.isNew) R.string.sync_new_password else R.string.sync_password)
    PasswordDialog(
        stringResource(R.string.sync),
        text,
        pending.isNew,
        problem = pending.problem,
        busy = model.busy,
        onConfirm = { model.previewSync(pending, it) },
        onDismiss = dismiss,
    )
}

/** What a sync with the computer is waiting for. */
@Composable
private fun ComputerDialog(model: AppModel, step: ComputerSync) {
    if (step is ComputerSync.Reviewing) {
        Review(step.preview, R.string.computer_sync_outgoing, model::applyComputerSync, model::cancelComputerSync)
        return
    }
    val failed = step is ComputerSync.Failed
    // Both sides are saving: there is nothing left to cancel.
    val canCancel = step != ComputerSync.Finishing
    AlertDialog(
        onDismissRequest = { if (canCancel) model.cancelComputerSync() },
        // Only the button ends it, not a tap beside the dialog.
        properties = DialogProperties(dismissOnClickOutside = false),
        title = { Text(stringResource(if (failed) R.string.computer_sync_failed else R.string.sync_with_computer)) },
        text = {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).semantics { liveRegion = LiveRegionMode.Polite },
                verticalArrangement = Arrangement.spacedBy(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                when (step) {
                    is ComputerSync.Failed -> Text(step.reason, Modifier.fillMaxWidth())
                    is ComputerSync.Asking -> {
                        Text(stringResource(R.string.computer_sync_compare), Modifier.fillMaxWidth())
                        Text(
                            step.code.chunked(3).joinToString(" "),
                            // Read digit by digit, not as a number.
                            Modifier.semantics { contentDescription = step.code.toList().joinToString(" ") },
                            color = MaterialTheme.colorScheme.onSurface,
                            style = MaterialTheme.typography.displaySmall,
                            fontFamily = FontFamily.Monospace,
                        )
                        LinearProgressIndicator(Modifier.fillMaxWidth())
                    }
                    else -> {
                        CircularProgressIndicator(Modifier.padding(top = 8.dp))
                        Text(
                            stringResource(
                                when (step) {
                                    ComputerSync.Connecting -> R.string.computer_sync_connecting
                                    ComputerSync.Reading -> R.string.computer_sync_reading
                                    else -> R.string.computer_sync_saving
                                },
                            ),
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
        },
        confirmButton = {
            if (canCancel) TextButton(model::cancelComputerSync) { Text(stringResource(if (failed) R.string.close else R.string.cancel)) }
        },
    )
}

@Composable
private fun Review(preview: SyncPreview, @StringRes outgoing: Int, onApply: (Map<String, SyncChoice>) -> Unit, onDismiss: () -> Unit) {
    val choices = remember(preview) { mutableStateMapOf<String, SyncChoice>() }
    Sheet(
        stringResource(R.string.review_sync),
        onDismiss,
        footer = { BigButton(stringResource(R.string.sync_apply), enabled = true, busy = false) { onApply(choices.toMap()) } },
    ) {
        for ((kind, title) in listOf(
            SyncChangeKind.CONFLICT to R.string.sync_conflicts,
            SyncChangeKind.DELETED to R.string.sync_deleted,
            SyncChangeKind.UPDATED to R.string.sync_updated,
            SyncChangeKind.ADDED to R.string.sync_added,
        )) {
            val changes = preview.changes.filter { it.kind == kind }
            if (changes.isEmpty()) continue
            if (kind == SyncChangeKind.CONFLICT) {
                Column {
                    SectionTitle(stringResource(title, changes.size))
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        for (change in changes) Conflict(change, choices[change.itemId] ?: SyncChoice.BOTH) { choices[change.itemId] = it }
                    }
                }
                continue
            }
            Section(stringResource(title, changes.size)) {
                val color = if (kind == SyncChangeKind.DELETED) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface
                for (change in changes) {
                    Text(change.title.ifBlank { stringResource(R.string.untitled) }, Modifier.fillMaxWidth().tile().padding(16.dp), color = color)
                }
            }
        }
        Notice(
            if (preview.isSealed) stringResource(R.string.sync_sealed)
            else stringResource(outgoing, preview.outgoing.toInt()),
        )
    }
}

/** What the user knows a part of an item by. */
@StringRes
private fun nameOf(field: String): Int = when (field) {
    "title" -> R.string.title
    "username" -> R.string.username
    "password" -> R.string.password
    "websiteUrl", "websiteAutofill", "additionalWebsites" -> R.string.website
    "notes" -> R.string.notes
    "totpSecret" -> R.string.one_time_password
    "passkeys" -> R.string.passkeys
    "customFields" -> R.string.own_fields
    else -> R.string.other_details
}

@Composable
private fun Conflict(change: SyncChange, chosen: SyncChoice, onChoose: (SyncChoice) -> Unit) = Section {
    Column(Modifier.fillMaxWidth().tile().padding(16.dp)) {
        Text(change.title.ifBlank { stringResource(R.string.untitled) }, style = MaterialTheme.typography.titleMedium)
        Text(
            stringResource(R.string.conflict_times, ago(change.mineAt), ago(change.theirsAt)),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (change.fields.isNotEmpty()) {
            val names = change.fields.map { nameOf(it) }.distinct().map { stringResource(it) }
            Text(stringResource(R.string.conflict_fields, names.joinToString(", ")), Modifier.padding(top = 6.dp), style = MaterialTheme.typography.bodyMedium)
        }
    }
    for ((choice, label) in listOf(
        SyncChoice.BOTH to R.string.keep_both,
        SyncChoice.MINE to R.string.keep_mine,
        SyncChoice.THEIRS to R.string.keep_theirs,
    )) ChoiceRow(stringResource(label), choice == chosen) { onChoose(choice) }
}
