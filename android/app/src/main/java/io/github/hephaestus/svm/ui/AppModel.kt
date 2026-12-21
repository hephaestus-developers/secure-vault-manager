package io.github.hephaestus.svm.ui

import android.app.Application
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.hephaestus.svm.App
import io.github.hephaestus.svm.Clipboard
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.SyncFileChanged
import io.github.hephaestus.svm.SyncRun
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import uniffi.svm_mobile.ItemSummary
import uniffi.svm_mobile.SyncChoice
import uniffi.svm_mobile.SyncLocation
import uniffi.svm_mobile.SyncPreview
import uniffi.svm_mobile.TotpCode
import uniffi.svm_mobile.Vault
import uniffi.svm_mobile.VaultException
import uniffi.svm_mobile.VaultInfo
import java.io.IOException
import java.security.GeneralSecurityException

enum class Phase { Loading, Setup, Locked, Open }

sealed interface Screen {
    data object Items : Screen
    data class Detail(val id: String) : Screen

    /** `id` is `null` for a new item. */
    data class Edit(val id: String?, val type: ItemType) : Screen
    data object Sync : Screen
    data object Settings : Screen
}

enum class Shelf { All, Favorites, Archive, Trash }

/** A sync that waits for the user: for a password when [preview] is `null`. */
data class PendingSync(val run: SyncRun, val isNew: Boolean, val preview: SyncPreview? = null, val problem: String? = null)

class AppModel(private val app: Application) : AndroidViewModel(app) {
    val session = (app as App).session
    val settings = session.settings
    private val clipboard = Clipboard(app, settings)

    var phase by mutableStateOf(Phase.Loading)
        private set
    var busy by mutableStateOf(false)
        private set

    /** Shown once after setting up. */
    var recoveryKey by mutableStateOf<String?>(null)
    var items by mutableStateOf<List<ItemSummary>>(emptyList())
        private set
    var vaults by mutableStateOf<List<VaultInfo>>(emptyList())
        private set
    val screens = mutableStateListOf<Screen>(Screen.Items)

    var query by mutableStateOf("")
    var shelf by mutableStateOf(Shelf.All)
    var type by mutableStateOf<ItemType?>(null)
    var vaultId by mutableStateOf<String?>(null)

    var biometricEnabled by mutableStateOf(false)
        private set
    var syncLocation by mutableStateOf<SyncLocation?>(null)
        private set
    var pendingSync by mutableStateOf<PendingSync?>(null)

    private val texts = Channel<String>(Channel.BUFFERED)
    val messages = texts.receiveAsFlow()

    /** What the list shows, for the chosen shelf, type, vault and search. */
    val shown: List<ItemSummary>
        get() = items.filter { item ->
            val onShelf = when (shelf) {
                Shelf.All -> !item.trashed && !item.archived
                Shelf.Favorites -> !item.trashed && item.favorite
                Shelf.Archive -> !item.trashed && item.archived
                Shelf.Trash -> item.trashed
            }
            onShelf && (type == null || item.category == type?.id) && (vaultId == null || item.vaultId == vaultId) && matches(item, query)
        }

    init {
        start {
            val exists = session.use { it.exists() }
            biometricEnabled = session.use { it.isBiometricEnabled() }
            phase = when {
                !exists -> Phase.Setup
                session.unlocked.value -> Phase.Open
                else -> Phase.Locked
            }
            session.unlocked.collect { open -> if (open) show() else hide() }
        }
    }

    /** Autofill may have saved something while the app was in the background. */
    fun onShown() {
        if (phase == Phase.Open) start { refresh() }
    }

    fun open(screen: Screen) {
        screens.add(screen)
    }

    fun back() {
        if (screens.size > 1) screens.removeAt(screens.lastIndex)
    }

    fun say(text: String) {
        texts.trySend(text)
    }

    // ── Opening ──

    fun create(name: String, password: String, thenSync: Boolean) = work {
        recoveryKey = session.use { it.create(name, password) }
        if (thenSync) open(Screen.Sync)
    }

    fun unlock(password: String) = work { session.use { it.unlock(password) } }

    fun recover(key: String, password: String) = work { session.use { it.unlockWithRecoveryKey(key, password) } }

    fun unlockWithFingerprint(activity: FragmentActivity) = work {
        try {
            if (session.biometrics.approve(activity, encrypt = false)) session.use { it.unlockBiometric() }
        } catch (_: GeneralSecurityException) {
            // New fingerprints were added, so Android threw the key away.
            session.use { it.disableBiometric() }
            biometricEnabled = false
            say(app.getString(R.string.biometric_reset))
        }
    }

    fun setFingerprint(activity: FragmentActivity, enabled: Boolean) = work {
        if (!enabled) {
            session.use { it.disableBiometric() }
        } else if (session.biometrics.approve(activity, encrypt = true)) {
            session.use { it.enableBiometric() }
        }
        biometricEnabled = session.use { it.isBiometricEnabled() }
    }

    fun lock() = session.lock()

    fun changePassword(old: String, new: String) = work {
        session.use { it.changePassword(old, new) }
        say(app.getString(R.string.password_changed))
    }

    // ── Items ──

    /** Reads something for a screen; `null` when it failed. */
    suspend fun <T> read(work: (Vault) -> T): T? = try {
        session.use(work)
    } catch (e: VaultException) {
        // A lock in between is no news: the lock screen is on its way.
        if (e !is VaultException.Locked) say(describe(e))
        null
    }

    suspend fun totp(id: String): TotpCode? = try {
        session.use { it.totp(id) }
    } catch (_: VaultException) {
        null
    }

    /** Saves the item and goes back to where editing began. */
    fun save(item: ItemDocument) = work {
        session.use { it.saveItemJson(item.toString()) }
        refresh()
        back()
    }

    /** Changes a flag such as `isFavorite`. */
    fun mark(id: String, flag: String, value: Boolean) = work {
        session.use {
            val item = ItemDocument(it.itemJson(id))
            item[flag] = value
            it.saveItemJson(item.toString())
        }
        refresh()
    }

    fun trash(id: String) = change { it.trashItem(id) }

    fun restore(id: String) = change { it.restoreItem(id) }

    fun delete(id: String) = change { it.deleteItem(id) }

    private fun change(action: (Vault) -> Unit) = work {
        session.use(action)
        refresh()
        back()
    }

    fun copy(text: String, secret: Boolean) {
        clipboard.copy(text, secret)
        say(app.getString(R.string.copied))
    }

    // ── Sync ──

    fun syncWith(uri: Uri, isNew: Boolean) {
        val run = SyncRun(app, uri, isNew)
        run.keepAccess()
        pendingSync = PendingSync(run, isNew)
    }

    fun syncAgain() {
        val location = syncLocation ?: return
        previewSync(PendingSync(SyncRun(app, Uri.parse(location.location), false), false), "")
    }

    /** An empty password means the one the vault remembers. */
    fun previewSync(pending: PendingSync, password: String) = work {
        pendingSync = null
        val preview = try {
            session.use { pending.run.preview(it, password) }
        } catch (e: IOException) {
            throw e
        } catch (e: VaultException) {
            pendingSync = pending.copy(problem = describe(e))
            return@work
        }
        if (preview.changes.isEmpty()) finishSync(pending, emptyMap()) else pendingSync = pending.copy(preview = preview)
    }

    fun applySync(pending: PendingSync, choices: Map<String, SyncChoice>) = work {
        pendingSync = null
        finishSync(pending, choices)
    }

    private suspend fun finishSync(pending: PendingSync, choices: Map<String, SyncChoice>) {
        try {
            val result = session.use { pending.run.apply(it, choices) }
            val changed = (result.added + result.updated + result.deleted + result.conflicts).toInt()
            say(
                if (changed == 0 && result.outgoing == 0u) app.getString(R.string.sync_nothing)
                else app.getString(R.string.sync_done, changed, result.outgoing.toInt()),
            )
        } finally {
            // Even when only writing the file failed, the vault may have changed.
            refresh()
        }
    }

    fun forgetSync() = work {
        session.use { it.syncForget() }
        refresh()
    }

    // ──

    private suspend fun refresh() {
        read { Triple(it.vaults(), it.items(), it.syncLocation()) }?.let { (vaults, items, location) ->
            this.vaults = vaults
            this.items = items.sortedBy { it.title.lowercase() }
            syncLocation = location
        }
    }

    private suspend fun show() {
        refresh()
        phase = Phase.Open
    }

    private fun hide() {
        if (phase != Phase.Open) return
        phase = Phase.Locked
        items = emptyList()
        vaults = emptyList()
        syncLocation = null
        pendingSync = null
        recoveryKey = null
        query = ""
        screens.clear()
        screens.add(Screen.Items)
    }

    private fun start(block: suspend () -> Unit) {
        viewModelScope.launch { block() }
    }

    /** Runs what a button started, one at a time, and tells the user when it fails. */
    private fun work(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        start {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                say(describe(e))
            } finally {
                busy = false
            }
        }
    }

    private fun describe(error: Exception): String = when (error) {
        is VaultException.Locked -> app.getString(R.string.error_locked)
        is VaultException.WrongPassword -> app.getString(R.string.error_wrong_password)
        is SyncFileChanged -> app.getString(R.string.error_sync_changed)
        is IOException, is SecurityException -> app.getString(R.string.error_file, error.message.orEmpty())
        is VaultException.NotFound -> error.detail
        is VaultException.Conflict -> error.detail
        is VaultException.Invalid -> error.detail
        is VaultException.Failed -> error.detail
        else -> error.message ?: error.javaClass.simpleName
    }

    companion object {
        fun matches(item: ItemSummary, query: String): Boolean {
            val words = query.trim().split(' ').filter(String::isNotEmpty)
            return words.all { word -> listOf(item.title, item.username, item.website).any { it.contains(word, ignoreCase = true) } }
        }
    }
}
