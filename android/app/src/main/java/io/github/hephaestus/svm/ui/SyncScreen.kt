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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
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
    val pick = {
        model.session.expectResult()
        open.launch(arrayOf("*/*"))
    }
    val location = model.syncLocation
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
                    Devices(connected = location != null)
                    Text(
                        stringResource(if (location == null) R.string.sync_not_set_up else R.string.sync_is_set_up),
                        Modifier.padding(top = 14.dp),
                        style = MaterialTheme.typography.titleLarge,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        if (location == null) stringResource(R.string.sync_text)
                        else stringResource(R.string.last_synced, ago(location.syncedAt)),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                        textAlign = TextAlign.Center,
                    )
                    if (location != null) {
                        BigButton(stringResource(R.string.sync_now), true, model.busy, Modifier.padding(top = 12.dp), model::syncAgain)
                    } else if (model.busy) {
                        // The first time there is no button yet that could show it.
                        CircularProgressIndicator(Modifier.padding(top = 12.dp).size(28.dp), strokeWidth = 3.dp)
                    }
                }
            }
            Section(stringResource(R.string.sync_file)) {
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
            Notice(stringResource(R.string.sync_limits))
        }
    }
}

/** This phone and the computer, with the file they share in between. */
@Composable
private fun Devices(connected: Boolean) = Row(verticalAlignment = Alignment.CenterVertically) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val color = if (connected) MaterialTheme.colorScheme.primary else quiet
    Badge(R.drawable.ic_phone, color, 56.dp)
    Link(color, connected)
    Badge(if (connected) R.drawable.ic_check else R.drawable.ic_lock, MaterialTheme.colorScheme.primary, 72.dp)
    Link(color, connected)
    Badge(R.drawable.ic_computer, color, 56.dp)
}

@Composable
private fun Link(color: Color, solid: Boolean) = Canvas(Modifier.size(40.dp, 2.dp)) {
    val dashes = if (solid) null else PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 5.dp.toPx()))
    drawLine(color.copy(alpha = 0.5f), Offset(0f, center.y), Offset(size.width, center.y), 2.dp.toPx(), StrokeCap.Round, dashes)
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
        text,
        pending.isNew,
        problem = pending.problem,
        busy = model.busy,
        onConfirm = { model.previewSync(pending, it) },
        onDismiss = dismiss,
    )
}

@Composable
private fun Review(preview: SyncPreview, onApply: (Map<String, SyncChoice>) -> Unit, onDismiss: () -> Unit) {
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
            else stringResource(R.string.sync_outgoing, preview.outgoing.toInt()),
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
