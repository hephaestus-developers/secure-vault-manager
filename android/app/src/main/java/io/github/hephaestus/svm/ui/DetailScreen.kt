package io.github.hephaestus.svm.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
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
        TopBar("", model::back) {
            if (doc == null) return@TopBar
            if (doc.isTrashed) {
                IconAction(R.drawable.ic_restore, R.string.restore) { model.restore(id) }
                IconAction(R.drawable.ic_trash, R.string.delete_forever, MaterialTheme.colorScheme.error) { deleting = true }
            } else {
                IconAction(
                    if (doc.isFavorite) R.drawable.ic_star_filled else R.drawable.ic_star,
                    if (doc.isFavorite) R.string.unfavorite else R.string.favorite,
                    if (doc.isFavorite) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurfaceVariant,
                ) { model.favorite(id, !doc.isFavorite) }
                IconAction(R.drawable.ic_edit, R.string.edit) { model.open(Screen.Edit(id, doc.type)) }
                More(model, doc)
            }
        }
    }) { space ->
        if (doc != null) {
            Column(
                Modifier.inside(space).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 32.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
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
            { open = false; model.archive(item.id, !item.isArchived) },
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
    Hero(model, item)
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
                    else -> Value(stringResource(field.label), value, model, secret = field.isSecret, isCard = item.type == ItemType.Card && field.path == "cardNumber")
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
            for (site in item.passkeySites) ActionRow(R.drawable.ic_passkey, site)
        }
        Text(
            stringResource(R.string.passkeys_text),
            Modifier.padding(horizontal = 4.dp),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
        stringResource(R.string.updated, ago(item.updatedAt)),
        Modifier.fillMaxWidth(),
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** What the item is: its sign and name, or the card itself. */
@Composable
private fun Hero(model: AppModel, item: ItemDocument) {
    val title = item["title"].ifBlank { stringResource(R.string.untitled) }
    if (item.type == ItemType.Card) {
        BankCard(title, item)
        return
    }
    Column(
        Modifier.fillMaxWidth().padding(bottom = 4.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        ItemIcon(item.type, title, 76.dp)
        Text(
            title,
            Modifier.padding(top = 10.dp).semantics { heading() },
            style = MaterialTheme.typography.headlineMedium,
            textAlign = TextAlign.Center,
        )
        val vault = model.vaults.firstOrNull { it.id == item["vaultId"] }?.name?.takeIf { model.vaults.size > 1 }
        Text(
            listOfNotNull(stringResource(item.type.label), vault).joinToString(" · "),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

/** A payment card, with no more of its number than a receipt shows. */
@Composable
private fun BankCard(title: String, item: ItemDocument) = Column(
    Modifier
        .fillMaxWidth()
        .heightIn(min = 204.dp)
        .clip(MaterialTheme.shapes.large)
        .background(Brush.linearGradient(listOf(Color(0xFF0D7480), Color(0xFF0B3F4B), Color(0xFF0F172A))))
        .padding(22.dp),
    verticalArrangement = Arrangement.SpaceBetween,
) {
    val pale = Color.White.copy(alpha = 0.78f)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, Modifier.semantics { heading() }, color = Color.White, style = MaterialTheme.typography.titleLarge)
            val bank = item["cardDetails.issuingBank"]
            if (bank.isNotEmpty() && bank != title) Text(bank, color = pale, style = MaterialTheme.typography.bodySmall)
        }
        SvmIcon(R.drawable.ic_card, modifier = Modifier.size(28.dp), tint = pale)
    }
    val digits = item["cardNumber"].filter(Char::isDigit)
    val end = if (digits.length >= 12) digits.takeLast(4) else "••••"
    Text("••••  ••••  ••••  $end", Modifier.padding(vertical = 20.dp), color = Color.White, fontFamily = Mono, style = MaterialTheme.typography.titleLarge, maxLines = 1)
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.Bottom) {
        Text(item["username"], Modifier.weight(1f), color = Color.White, style = MaterialTheme.typography.titleSmall)
        Text(item["cardExpiry"], color = Color.White, fontFamily = Mono, style = MaterialTheme.typography.titleSmall)
        Text(item["cardDetails.cardType"], color = Color.White, style = MaterialTheme.typography.titleSmall)
    }
}

/** A secret with its digits and symbols in colours, so that `0` and `O` are not mixed up. */
@Composable
fun coloured(secret: String): AnnotatedString {
    val colors = MaterialTheme.colorScheme
    return buildAnnotatedString {
        for (char in secret) {
            when {
                char.isDigit() -> withStyle(SpanStyle(colors.primary)) { append(char) }
                char.isLetter() || char.isWhitespace() || char.isSurrogate() -> append(char)
                else -> withStyle(SpanStyle(colors.tertiary)) { append(char) }
            }
        }
    }
}

/** A row that copies its value when tapped. */
@Composable
private fun Value(label: String, value: String, model: AppModel, secret: Boolean = false, isCard: Boolean = false, action: @Composable () -> Unit = {}) {
    var shown by remember(value) { mutableStateOf(!secret) }
    Row(
        Modifier
            .fillMaxWidth()
            .tile()
            .clickable(onClickLabel = stringResource(R.string.copy)) { model.copy(value, secret) }
            .padding(start = 16.dp, end = 4.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            val text = when {
                !shown -> AnnotatedString(MASK)
                isCard -> CardNumber.filter(AnnotatedString(value)).text
                secret -> coloured(value)
                else -> AnnotatedString(value)
            }
            Text(text, Modifier.padding(top = 2.dp), fontFamily = if (secret) Mono else null, style = MaterialTheme.typography.bodyLarge)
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
    var isRead by remember(id) { mutableStateOf(false) }
    val code by produceState<TotpCode?>(null, id) {
        while (true) {
            value = model.totp(id)
            isRead = true
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    val now = code
    if (now == null && isRead) {
        Text(stringResource(R.string.totp_invalid), Modifier.fillMaxWidth().tile().padding(16.dp), color = MaterialTheme.colorScheme.error)
        return
    }
    // Too late to type it in.
    val color = if (now != null && now.secondsLeft.toInt() <= 5) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
    Row(
        Modifier
            .fillMaxWidth()
            .tile()
            .clickable(now != null, stringResource(R.string.copy)) { now?.let { model.copy(it.code, secret = true) } }
            .padding(start = 16.dp, end = 4.dp, top = 12.dp, bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.one_time_password), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            // The dots are there only until the first code is.
            val digits = now?.code ?: "••••••"
            val half = (digits.length + 1) / 2
            Text(
                digits.chunked(half).joinToString(" "),
                color = color,
                style = MaterialTheme.typography.headlineMedium,
                fontFamily = Mono,
                fontWeight = FontWeight.Medium,
            )
        }
        if (now != null) Box(contentAlignment = Alignment.Center) {
            CircularProgressIndicator(
                { now.secondsLeft.toFloat() / now.period.toFloat() },
                Modifier.size(38.dp),
                color = color,
                strokeWidth = 3.dp,
                trackColor = MaterialTheme.colorScheme.outlineVariant,
            )
            Text("${now.secondsLeft}", color = color, style = MaterialTheme.typography.labelSmall)
        }
        IconAction(R.drawable.ic_copy, R.string.copy) { now?.let { model.copy(it.code, secret = true) } }
    }
}

fun openWebsite(context: Context, address: String) {
    val url = if ("://" in address) address else "https://$address"
    // Only web pages: a stored address must not start anything else on the phone.
    val uri = Uri.parse(url).takeIf { it.scheme.equals("https", true) || it.scheme.equals("http", true) } ?: return
    try {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri))
    } catch (_: ActivityNotFoundException) {
        // No browser: the address can still be copied.
    }
}
