package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.FieldKind
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.plain
import uniffi.svm_mobile.ItemSummary

private val Shelf.label
    get() = when (this) {
        Shelf.All -> R.string.all_items
        Shelf.Favorites -> R.string.favorites
        Shelf.Archive -> R.string.archive
        Shelf.Trash -> R.string.trash
    }

private val Shelf.icon
    @DrawableRes get() = when (this) {
        Shelf.All -> R.drawable.ic_items
        Shelf.Favorites -> R.drawable.ic_star
        Shelf.Archive -> R.drawable.ic_archive
        Shelf.Trash -> R.drawable.ic_trash
    }

@Composable
fun ItemsScreen(model: AppModel) {
    var adding by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    var emptying by remember { mutableStateOf(false) }
    var held by remember { mutableStateOf<ItemSummary?>(null) }
    val isEmpty = model.items.isEmpty()
    val focus = LocalFocusManager.current
    val density = LocalDensity.current
    val keyboard = WindowInsets.ime
    // Only while this screen is the one shown, not while it slides away.
    BackHandler(model.isNarrowed && model.screens.last() == Screen.Items) {
        // Going back with the keyboard open is about the keyboard: the results are behind it.
        if (keyboard.getBottom(density) == 0) model.widen()
        focus.clearFocus()
    }
    MainScreen(
        model,
        topBar = { Header(model) { choosing = true } },
        button = {
            if (model.canAdd) FloatingActionButton(
                { adding = true },
                shape = MaterialTheme.shapes.large,
                containerColor = MaterialTheme.colorScheme.primary,
            ) { SvmIcon(R.drawable.ic_plus, R.string.add_item, Modifier.size(26.dp), MaterialTheme.colorScheme.onPrimary) }
        },
    ) { space ->
        Column(Modifier.inside(space)) {
            if (!isShort()) SearchField(model.query, { model.query = it }, Modifier.padding(horizontal = 16.dp))
            if (!isEmpty) TypeFilter(model)
            val shown = model.shown
            if (model.shelf == Shelf.Trash && shown.isNotEmpty() && shown.size == model.count(Shelf.Trash)) {
                TextButton({ emptying = true }, Modifier.align(Alignment.End).padding(horizontal = 8.dp), enabled = !model.busy) {
                    Text(stringResource(R.string.empty_trash), color = MaterialTheme.colorScheme.error)
                }
            }
            if (shown.isEmpty()) Nothing(model)
            // Another selection starts at its top.
            else key(model.shelf, model.type, model.vaultId, model.query) {
                ItemList(shown, byName = model.query.isBlank(), onHold = { held = it }) { model.open(Screen.Detail(it.id)) }
            }
        }
    }
    if (adding) {
        AddSheet({ adding = false }) {
            adding = false
            model.open(Screen.Edit(null, it))
        }
    }
    if (choosing) PlaceSheet(model, onAdd = { naming = true }) { choosing = false }
    if (naming) VaultNameDialog(model, null) { naming = false }
    held?.let { item -> HeldSheet(model, item) { held = null } }
    if (emptying) {
        ConfirmDialog(
            stringResource(R.string.empty_trash),
            stringResource(R.string.empty_trash_text, model.count(Shelf.Trash)),
            stringResource(R.string.delete),
            danger = true,
            onConfirm = model::emptyTrash,
            onDismiss = { emptying = false },
        )
    }
}

/** What a long press offers: the usual reasons to open an item, without opening it. */
@Composable
private fun HeldSheet(model: AppModel, item: ItemSummary, onDismiss: () -> Unit) = Sheet(item.title.ifBlank { stringResource(R.string.untitled) }, onDismiss) {
    val context = LocalContext.current
    val read by produceState<ItemDocument?>(null, item.id) { value = model.read { ItemDocument(it.itemJson(item.id)) } }
    val document = read
    val act = { action: () -> Unit -> onDismiss(); action() }
    Section {
        if (document != null) {
            val fields = document.type.fields.filter { document[it.path].isNotEmpty() }
            for (field in fields.filter { it.kind != FieldKind.Url && it.kind != FieldKind.Totp }.take(4)) {
                LinkRow(R.drawable.ic_copy, stringResource(R.string.copy_field, stringResource(field.label))) {
                    act { model.copy(document[field.path], field.isSecret) }
                }
            }
            if (item.hasTotp && !item.trashed) {
                LinkRow(R.drawable.ic_clock, stringResource(R.string.copy_field, stringResource(R.string.one_time_password))) {
                    act { model.copyTotp(item.id) }
                }
            }
            fields.firstOrNull { it.kind == FieldKind.Url }?.let { field ->
                LinkRow(R.drawable.ic_external_link, stringResource(R.string.open_website), document[field.path]) {
                    act { openWebsite(context, document[field.path]) }
                }
            }
        }
        if (!item.trashed) {
            LinkRow(
                if (item.favorite) R.drawable.ic_star_filled else R.drawable.ic_star,
                stringResource(if (item.favorite) R.string.unfavorite else R.string.favorite),
                tint = MaterialTheme.colorScheme.tertiary,
            ) { act { model.favorite(item.id, !item.favorite) } }
        }
    }
}

/** Where the list is, which opens the other places, and the lock. Holds the search too when there is little height. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Header(model: AppModel, onChoose: () -> Unit) = Box(
    Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).windowInsetsPadding(TopAppBarDefaults.windowInsets),
) {
    Row(Modifier.padding(start = 8.dp, end = 16.dp, top = 8.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        val short = isShort()
        Box(if (short) Modifier else Modifier.weight(1f)) {
            Column(
                Modifier
                    .clip(MaterialTheme.shapes.medium)
                    .clickable(onClickLabel = stringResource(R.string.choose), role = Role.Button, onClick = onChoose)
                    .padding(horizontal = 12.dp, vertical = 4.dp),
            ) {
                val vault = model.vaults.firstOrNull { it.id == model.vaultId } ?: model.vaults.singleOrNull()
                Text(
                    vault?.name ?: stringResource(R.string.all_vaults),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(model.shelf.label), Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium)
                    SvmIcon(R.drawable.ic_chevron)
                }
            }
        }
        if (short) SearchField(model.query, { model.query = it }, Modifier.weight(1f).padding(horizontal = 12.dp))
        FilledTonalIconButton(
            model::lock,
            Modifier.size(48.dp).border(hairline(), MaterialTheme.shapes.medium),
            shape = MaterialTheme.shapes.medium,
            colors = IconButtonDefaults.filledTonalIconButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        ) { SvmIcon(R.drawable.ic_lock, R.string.lock, tint = MaterialTheme.colorScheme.onSurface) }
    }
}

private val TABS = listOf(
    Triple(Screen.Items, R.drawable.ic_items, R.string.items),
    Triple(Screen.Sync, R.drawable.ic_refresh, R.string.sync),
    Triple(Screen.Settings, R.drawable.ic_settings, R.string.settings),
)

/** One of the main screens, with the way to the others: below it, or beside it when there is little height. */
@Composable
fun MainScreen(model: AppModel, topBar: @Composable () -> Unit, button: @Composable () -> Unit = {}, content: @Composable (PaddingValues) -> Unit) {
    if (!isShort()) {
        Scaffold(topBar = topBar, bottomBar = { Tabs(model) }, floatingActionButton = button, content = content)
        return
    }
    Row {
        SideTabs(model)
        Scaffold(
            // The tabs already stay clear of this edge.
            Modifier.weight(1f).consumeWindowInsets(WindowInsets.safeDrawing.only(WindowInsetsSides.Start)),
            topBar = topBar,
            floatingActionButton = button,
            content = content,
        )
    }
}

@Composable
private fun SideTabs(model: AppModel) = NavigationRail(
    Modifier.fillMaxHeight(),
    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    windowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical + WindowInsetsSides.Start),
) {
    val current = model.screens.last()
    for ((screen, icon, label) in TABS) {
        val chosen = screen == current
        NavigationRailItem(
            chosen,
            { model.goTo(screen) },
            { SvmIcon(icon, tint = if (chosen) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant) },
            label = { Text(stringResource(label)) },
        )
    }
}

@Composable
private fun Tabs(model: AppModel) = NavigationBar(
    Modifier.background(MaterialTheme.colorScheme.outlineVariant).padding(top = 1.dp),
    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    tonalElevation = 0.dp,
) {
    val current = model.screens.last()
    for ((screen, icon, label) in TABS) {
        val chosen = screen == current
        NavigationBarItem(
            chosen,
            { model.goTo(screen) },
            { SvmIcon(icon, tint = if (chosen) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant) },
            label = { Text(stringResource(label)) },
        )
    }
}

@Composable
private fun PlaceSheet(model: AppModel, onAdd: () -> Unit, onDismiss: () -> Unit) = Sheet(stringResource(R.string.items), onDismiss) {
    Section {
        for (shelf in Shelf.entries) {
            ChoiceRow(stringResource(shelf.label), model.shelf == shelf, icon = shelf.icon, count = model.count(shelf)) {
                model.shelf = shelf
                // The chosen type may have nothing in the new place.
                model.type = null
                onDismiss()
            }
        }
    }
    Section(stringResource(R.string.vaults)) {
        // Only one needs no "all".
        for (vault in listOf(null).filter { model.vaults.size > 1 } + model.vaults) {
            ChoiceRow(vault?.name ?: stringResource(R.string.all_vaults), model.vaultId == vault?.id || model.vaults.size == 1, icon = if (vault == null) R.drawable.ic_items else R.drawable.ic_lock) {
                model.vaultId = vault?.id
                model.type = null
                onDismiss()
            }
        }
        AddRow(stringResource(R.string.new_vault)) {
            onDismiss()
            onAdd()
        }
    }
}

@Composable
private fun AddSheet(onDismiss: () -> Unit, onChoose: (ItemType) -> Unit) = Sheet(stringResource(R.string.add_item), onDismiss) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (row in ItemType.entries.chunked(3)) {
            // All as high as the one with the longest name.
            Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                for (type in row) {
                    Column(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clip(MaterialTheme.shapes.large)
                            .tile()
                            .border(hairline(), MaterialTheme.shapes.large)
                            .clickable(role = Role.Button) { onChoose(type) }
                            .heightIn(min = 104.dp)
                            .padding(horizontal = 6.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        TypeIcon(type)
                        Text(stringResource(type.label), style = MaterialTheme.typography.labelMedium, textAlign = TextAlign.Center)
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
fun SearchField(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) {
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    TextField(
        query,
        onChange,
        modifier.fillMaxWidth().border(if (focused) focusLine() else hairline(), MaterialTheme.shapes.medium),
        placeholder = { Text(stringResource(R.string.search)) },
        leadingIcon = { SvmIcon(R.drawable.ic_search) },
        trailingIcon = { if (query.isNotEmpty()) IconAction(R.drawable.ic_close, R.string.clear) { onChange("") } },
        singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
        interactionSource = interactions,
        shape = MaterialTheme.shapes.medium,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
    )
}

/** One chip for each type there is something of. */
@Composable
private fun TypeFilter(model: AppModel) {
    val types = model.types
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (types.size < 2) return@Row
        for (type in listOf(null) + types) {
            val chosen = model.type == type
            FilterChip(
                chosen,
                { model.type = type },
                { Text(stringResource(type?.label ?: R.string.all_types), Modifier.padding(vertical = 8.dp)) },
                leadingIcon = type?.let {
                    { SvmIcon(it.icon, modifier = Modifier.size(18.dp), tint = if (chosen) MaterialTheme.colorScheme.onPrimary else categoryColor(it.color)) }
                },
                shape = MaterialTheme.shapes.small,
                colors = FilterChipDefaults.filterChipColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                    selectedContainerColor = MaterialTheme.colorScheme.primary,
                    selectedLabelColor = MaterialTheme.colorScheme.onPrimary,
                ),
                border = if (chosen) null else hairline(),
            )
        }
    }
}

@Composable
private fun Nothing(model: AppModel) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
    verticalArrangement = Arrangement.Center,
) {
    when {
        model.items.isEmpty() -> Blank(R.drawable.ic_lock, stringResource(R.string.empty_vault), stringResource(R.string.empty_vault_text)) {
            SideButton(stringResource(R.string.sync_with_computer), modifier = Modifier.padding(top = 12.dp), icon = R.drawable.ic_refresh) { model.goTo(Screen.Sync) }
        }
        model.query.isBlank() && model.type == null -> Blank(model.shelf.icon, stringResource(R.string.shelf_empty))
        else -> Blank(R.drawable.ic_search, stringResource(R.string.nothing_found), stringResource(R.string.nothing_found_text))
    }
}

/** From this many on, a list is told apart by first letters. Fewer are found at a glance, and more of them fit without. */
private const val LETTERS_FROM = 30

/** The items as groups: favourites, then the others, by first letter when they are many; or one group when [byName] is off. */
@Composable
fun ItemList(items: List<ItemSummary>, byName: Boolean, bottom: Dp = 96.dp, onHold: ((ItemSummary) -> Unit)? = null, onOpen: (ItemSummary) -> Unit) {
    val favorites = stringResource(R.string.favorites)
    val rest = stringResource(R.string.other_items)
    val groups = remember(items, byName, favorites, rest) {
        val (starred, others) = if (byName) items.partition { it.favorite } else Pair(emptyList(), items)
        val named = when {
            !byName || others.size < LETTERS_FROM -> listOf(rest.takeIf { starred.isNotEmpty() } to others)
            else -> others.groupBy { letterOf(it.title) }.toList()
        }
        (listOf(favorites to starred) + named).filter { it.second.isNotEmpty() }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = bottom)) {
        for ((name, group) in groups) group(name, group, onHold, onOpen)
    }
}

/** `A` for `Ảnh` as well, but `Đ` for itself. */
private fun letterOf(title: String): String {
    val first = title.trim().firstOrNull()?.takeIf(Char::isLetter) ?: return "#"
    return if (first in "đĐ") "Đ" else plain(first.toString()).uppercase()
}

private fun LazyListScope.group(name: String?, items: List<ItemSummary>, onHold: ((ItemSummary) -> Unit)?, onOpen: (ItemSummary) -> Unit) {
    if (name != null) item("title $name") { SectionTitle(name, Modifier.padding(top = 12.dp)) }
    itemsIndexed(items, key = { _, item -> item.id }) { index, item ->
        ItemRow(item, Modifier.groupRow(index == 0, index == items.lastIndex), onHold?.let { { it(item) } }) { onOpen(item) }
    }
}

@Composable
private fun ItemRow(item: ItemSummary, modifier: Modifier, onHold: (() -> Unit)?, onClick: () -> Unit) = Row(
    modifier.fillMaxWidth()
        .combinedClickable(onLongClickLabel = stringResource(R.string.more), onLongClick = onHold, onClick = onClick)
        .padding(horizontal = 14.dp, vertical = 10.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val type = ItemType.of(item.category)
    ItemIcon(type, item.title, 40.dp)
    Column(Modifier.weight(1f)) {
        Text(
            item.title.ifBlank { stringResource(R.string.untitled) },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodyLarge,
            fontWeight = FontWeight.Medium,
        )
        Text(
            item.username.ifBlank { item.website }.ifBlank { stringResource(type.label) },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (item.hasPasskey) SvmIcon(R.drawable.ic_passkey, R.string.passkeys, Modifier.size(18.dp))
    if (item.hasTotp) SvmIcon(R.drawable.ic_clock, R.string.has_one_time_password, Modifier.size(18.dp))
    if (item.favorite) SvmIcon(R.drawable.ic_star_filled, R.string.favorites, Modifier.size(18.dp), MaterialTheme.colorScheme.tertiary)
}
