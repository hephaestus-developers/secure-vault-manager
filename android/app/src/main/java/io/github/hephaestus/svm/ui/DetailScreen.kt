package io.github.hephaestus.svm.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.FieldKind
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import kotlinx.coroutines.delay
import uniffi.svm_mobile.TotpCode

private const val MASK = "••••••••"

@Composable
fun DetailScreen(model: AppModel, id: String) {
    // `items` changes after every edit, which reads the item again.
    val item by produceState<ItemDocument?>(null, id, model.items) {
        value = if (model.items.any { it.id == id }) model.read { ItemDocument(it.itemJson(id)) } else null
    }
    var deleting by remember { mutableStateOf(false) }
    val doc = item
    Scaffold(topBar = {
        TopBar(doc?.let { stringResource(it.type.label) }.orEmpty(), model::back) {
            if (doc == null) return@TopBar
            if (doc.isTrashed) {
                IconAction(R.drawable.ic_restore, R.string.restore) { model.restore(id) }
                IconAction(R.drawable.ic_trash, R.string.delete_forever, MaterialTheme.colorScheme.error) { deleting = true }
            } else {
                IconAction(
                    if (doc.isFavorite) R.drawable.ic_star_filled else R.drawable.ic_star,
                    if (doc.isFavorite) R.string.unfavorite else R.string.favorite,
                    if (doc.isFavorite) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurfaceVariant,
                ) { model.mark(id, "isFavorite", !doc.isFavorite) }
                IconAction(R.drawable.ic_edit, R.string.edit) { model.open(Screen.Edit(id, doc.type)) }
                More(model, doc)
            }
        }
    }) { space ->
        if (doc != null) {
            Column(
                Modifier.padding(space).verticalScroll(rememberScrollState()).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) { Contents(model, doc) }
        }
    }
    if (deleting) {
        ConfirmDialog(
            stringResource(R.string.delete_forever),
            stringResource(R.string.delete_forever_text),
            stringResource(R.string.delete),
            danger = true,
            onConfirm = { model.delete(id) },
            onDismiss = { deleting = false },
        )
    }
}

@Composable
private fun More(model: AppModel, item: ItemDocument) = Box {
    var open by remember { mutableStateOf(false) }
    IconAction(R.drawable.ic_more, R.string.more) { open = true }
    DropdownMenu(open, { open = false }) {
        DropdownMenuItem(
            { Text(stringResource(if (item.isArchived) R.string.unarchive else R.string.move_to_archive)) },
            { open = false; model.mark(item.id, "isArchived", !item.isArchived) },
            leadingIcon = { SvmIcon(R.drawable.ic_archive) },
        )
        DropdownMenuItem(
            { Text(stringResource(R.string.move_to_trash)) },
            { open = false; model.trash(item.id) },
            leadingIcon = { SvmIcon(R.drawable.ic_trash) },
        )
    }
}

@Composable
private fun Contents(model: AppModel, item: ItemDocument) {
    val context = LocalContext.current
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
        TypeIcon(item.type)
        Text(item["title"].ifBlank { stringResource(R.string.untitled) }, style = MaterialTheme.typography.headlineSmall)
    }
    val fields = item.type.fields.filter { item[it.path].isNotEmpty() }
    if (fields.isNotEmpty()) {
        Section {
            for (field in fields) {
                val value = item[field.path]
                when (field.kind) {
                    FieldKind.Totp -> TotpRow(model, item.id)
                    FieldKind.Url -> Value(stringResource(field.label), value, model) {
                        IconAction(R.drawable.ic_external_link, R.string.open_website) { openWebsite(context, value) }
                    }
                    else -> Value(stringResource(field.label), value, model, secret = field.isSecret)
                }
            }
            for (website in item.moreWebsites) {
                Value(stringResource(R.string.website), website, model) {
                    IconAction(R.drawable.ic_external_link, R.string.open_website) { openWebsite(context, website) }
                }
            }
        }
    }
    if (item.passkeySites.isNotEmpty()) {
        Section(stringResource(R.string.passkeys)) {
            for (site in item.passkeySites) {
                Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    SvmIcon(R.drawable.ic_passkey)
                    Text(site)
                }
            }
            Text(
                stringResource(R.string.passkeys_text),
                Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    val own = item.ownFields.filter { it.value.isNotEmpty() }
    if (own.isNotEmpty()) {
        Section(stringResource(if (item.type == ItemType.Environment) R.string.variables else R.string.own_fields)) {
            for (field in own) {
                val value = when {
                    field.kind != "boolean" -> field.value
                    field.value == "true" -> stringResource(R.string.yes)
                    else -> stringResource(R.string.no)
                }
                Value(field.label, value, model, secret = field.kind == "concealed")
            }
        }
    }
    if (item["notes"].isNotEmpty()) {
        Section { Value(stringResource(R.string.notes), item["notes"], model, secret = false) }
    }
    Text(
        stringResource(R.string.updated, DateUtils.getRelativeTimeSpanString(item.updatedAt)),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** A row that copies its value when tapped. */
@Composable
private fun Value(label: String, value: String, model: AppModel, secret: Boolean = false, action: @Composable () -> Unit = {}) {
    var shown by remember(value) { mutableStateOf(!secret) }
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(R.string.copy)) { model.copy(value, secret) }
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(if (shown) value else MASK, fontFamily = if (secret) FontFamily.Monospace else null)
        }
        action()
        if (secret) {
            IconAction(if (shown) R.drawable.ic_eye_off else R.drawable.ic_eye, if (shown) R.string.hide else R.string.show) { shown = !shown }
        }
        IconAction(R.drawable.ic_copy, R.string.copy) { model.copy(value, secret) }
    }
}

@Composable
private fun TotpRow(model: AppModel, id: String) {
    val code by produceState<TotpCode?>(null, id) {
        while (true) {
            value = model.totp(id)
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    val now = code
    if (now == null) {
        Text(stringResource(R.string.totp_invalid), Modifier.padding(16.dp), color = MaterialTheme.colorScheme.error)
        return
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(R.string.copy)) { model.copy(now.code, secret = true) }
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.one_time_password), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            val half = (now.code.length + 1) / 2
            Text(now.code.chunked(half).joinToString(" "), style = MaterialTheme.typography.titleLarge, fontFamily = FontFamily.Monospace)
        }
        CircularProgressIndicator({ now.secondsLeft.toFloat() / now.period.toFloat() }, Modifier.size(22.dp), strokeWidth = 3.dp)
        IconAction(R.drawable.ic_copy, R.string.copy) { model.copy(now.code, secret = true) }
    }
}

private fun openWebsite(context: Context, address: String) {
    val url = if ("://" in address) address else "https://$address"
    // Only web pages: a stored address must not start anything else on the phone.
    val uri = Uri.parse(url).takeIf { it.scheme.equals("https", true) || it.scheme.equals("http", true) } ?: return
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri))
    } catch (_: ActivityNotFoundException) {
        // No browser: the address can still be copied.
    }
}
