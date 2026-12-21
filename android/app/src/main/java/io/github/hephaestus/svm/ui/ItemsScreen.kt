package io.github.hephaestus.svm.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.ItemSummary

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ItemsScreen(model: AppModel) {
    var adding by remember { mutableStateOf(false) }
    Scaffold(
        topBar = {
            TopBar(stringResource(R.string.app_short_name)) {
                IconAction(R.drawable.ic_refresh, R.string.sync) { model.open(Screen.Sync) }
                IconAction(R.drawable.ic_settings, R.string.settings) { model.open(Screen.Settings) }
                IconAction(R.drawable.ic_lock, R.string.lock) { model.lock() }
            }
        },
        floatingActionButton = {
            FloatingActionButton({ adding = true }, containerColor = MaterialTheme.colorScheme.primary) {
                SvmIcon(R.drawable.ic_plus, R.string.add_item, tint = MaterialTheme.colorScheme.onPrimary)
            }
        },
    ) { space ->
        Column(Modifier.padding(space)) {
            SearchField(model.query, { model.query = it }, Modifier.padding(horizontal = 16.dp))
            Filters(model)
            val shown = model.shown
            if (shown.isEmpty()) Empty(model) else {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 96.dp),
                ) {
                    items(shown, key = { it.id }) { item -> ItemRow(item) { model.open(Screen.Detail(item.id)) } }
                }
            }
        }
    }
    if (adding) {
        ModalBottomSheet({ adding = false }) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
                for (type in ItemType.entries) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                adding = false
                                model.open(Screen.Edit(null, type))
                            }
                            .padding(horizontal = 20.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TypeIcon(type)
                        Text(stringResource(type.label))
                    }
                }
            }
        }
    }
}

@Composable
fun SearchField(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) = OutlinedTextField(
    query,
    onChange,
    modifier.fillMaxWidth(),
    placeholder = { Text(stringResource(R.string.search)) },
    leadingIcon = { SvmIcon(R.drawable.ic_search) },
    trailingIcon = { if (query.isNotEmpty()) IconAction(R.drawable.ic_close, R.string.clear) { onChange("") } },
    singleLine = true,
    shape = MaterialTheme.shapes.large,
)

@Composable
private fun Filters(model: AppModel) = Row(
    Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp),
) {
    if (model.vaults.size > 1) {
        val vault = model.vaults.firstOrNull { it.id == model.vaultId }
        Choice(vault?.name ?: stringResource(R.string.all_vaults), vault != null, listOf(null) + model.vaults, { it?.name ?: stringResource(R.string.all_vaults) }) { model.vaultId = it?.id }
    }
    val type = model.type
    Choice(stringResource(type?.label ?: R.string.all_types), type != null, listOf(null) + ItemType.entries, { stringResource(it?.label ?: R.string.all_types) }) { model.type = it }
    for ((shelf, label) in listOf(Shelf.Favorites to R.string.favorites, Shelf.Archive to R.string.archive, Shelf.Trash to R.string.trash)) {
        FilterChip(model.shelf == shelf, { model.shelf = if (model.shelf == shelf) Shelf.All else shelf }, { Text(stringResource(label)) })
    }
}

/** A chip that opens a menu. */
@Composable
private fun <T> Choice(label: String, selected: Boolean, options: List<T>, name: @Composable (T) -> String, onChoose: (T) -> Unit) = Box {
    var open by remember { mutableStateOf(false) }
    FilterChip(selected, { open = true }, { Text(label) }, trailingIcon = { SvmIcon(R.drawable.ic_chevron, modifier = Modifier.size(16.dp)) })
    DropdownMenu(open, { open = false }) {
        for (option in options) {
            DropdownMenuItem({ Text(name(option)) }, {
                open = false
                onChoose(option)
            })
        }
    }
}

@Composable
private fun Empty(model: AppModel) = Column(
    Modifier.fillMaxSize().padding(32.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    val nothing = model.items.isEmpty()
    Text(stringResource(if (nothing) R.string.empty_vault else R.string.nothing_found), style = MaterialTheme.typography.titleMedium)
    if (nothing) Text(stringResource(R.string.empty_vault_text), textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
fun ItemRow(item: ItemSummary, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 9.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val type = ItemType.of(item.category)
    TypeIcon(type)
    Column(Modifier.weight(1f)) {
        Text(item.title.ifBlank { stringResource(R.string.untitled) }, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(
            item.username.ifBlank { item.website }.ifBlank { stringResource(type.label) },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (item.favorite) SvmIcon(R.drawable.ic_star_filled, R.string.favorite, Modifier.size(16.dp), MaterialTheme.colorScheme.tertiary)
}
