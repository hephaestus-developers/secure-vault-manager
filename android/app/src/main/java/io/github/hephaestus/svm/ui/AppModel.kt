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
import io.github.hephaestus.svm.ComputerSync
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.SyncFileChanged
import io.github.hephaestus.svm.SyncRun
import io.github.hephaestus.svm.connectToComputer
import io.github.hephaestus.svm.plain
import io.github.hephaestus.svm.speaking
import java.io.IOException
import java.security.GeneralSecurityException
import java.text.Collator
import kotlin.concurrent.thread
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.svm_mobile.ComputerLink
import uniffi.svm_mobile.ItemSummary
import uniffi.svm_mobile.SyncChoice
import uniffi.svm_mobile.SyncLocation
import uniffi.svm_mobile.SyncPreview
import uniffi.svm_mobile.TotpCode
import uniffi.svm_mobile.Vault
import uniffi.svm_mobile.VaultException
import uniffi.svm_mobile.VaultInfo

enum class Phase { Loading, Setup, Locked, Open }

sealed interface Screen {
    data object Items : Screen
    data class Detail(val id: String) : Screen

    /** `id` is `null` for a new item. */
    data class Edit(val id: String?, val type: ItemType) : Screen
    data object Sync : Screen
    data object Settings : Screen
    data object Vaults : Screen
}

enum class Shelf { All, Favorites, Archive, Trash }

/** A sync that waits for the user: for a password when [preview] is `null`. */
data class PendingSync(val run: SyncRun, val isNew: Boolean, val preview: SyncPreview? = null, val problem: String? = null)

/** A line shown for a moment, with a way back when there is one. */
class Message(val text: String, val undo: (() -> Unit)? = null)

class AppModel(private val app: Application) : AndroidViewModel(app) {
    val session = (app as App).session
    val settings = session.settings
    private val clipboard = Clipboard(app, settings)

    var phase by mutableStateOf(Phase.Loading)
        private set
    var busy by mutableStateOf(false)
        private set

    /** Why the last try to open the vault failed. */
    var openProblem by mutableStateOf<String?>(null)

    /** Whether the lock screen may ask for the fingerprint by itself: not after the user locked the vault. */
    var askFingerprint by mutableStateOf(true)

    /**
     * Whether to ask for it now. The lock screen is still there while the door opens: asking
     * then would want a second proof from somebody who is already in.
     */
    val asksFingerprint get() = phase == Phase.Locked && biometricEnabled && askFingerprint

    /** Shown until the user says it is saved, also when the vault was locked in between: nothing can show it again. */
    var recoveryKey by mutableStateOf<String?>(null)
    var items by mutableStateOf<List<ItemSummary>>(emptyList())
        private set
    var vaults by mutableStateOf<List<VaultInfo>>(emptyList())
        private set
    val screens = mutableStateListOf<Screen>(Screen.Items)

    /** What is being typed on the [Screen.Edit], which must outlive turning the phone. */
    var draft: Pair<Screen.Edit, Draft>? = null

    var query by mutableStateOf("")
    var shelf by mutableStateOf(Shelf.All)
    var type by mutableStateOf<ItemType?>(null)
    var vaultId by mutableStateOf<String?>(null)

    var biometricEnabled by mutableStateOf(false)
        private set
    var syncLocation by mutableStateOf<SyncLocation?>(null)
        private set
    var pendingSync by mutableStateOf<PendingSync?>(null)

    /** The sync with a computer that is going on. */
    var computerSync by mutableStateOf<ComputerSync?>(null)
        private set
    private var computerJob: Job? = null
    private var computer: ComputerLink? = null

    private val texts = Channel<Message>(Channel.BUFFERED)
    val messages = texts.receiveAsFlow()

    /** What the list shows, for the chosen shelf, type, vault and search. */
    val shown: List<ItemSummary>
        get() = on(shelf).filter { (type == null || ItemType.of(it.category) == type) && matches(it, query) }

    /** Whether something is hidden from the list, which going back shows again. */
    val isNarrowed get() = query.isNotEmpty() || type != null || shelf != Shelf.All

    /** New items are not trashed or archived, so they are not made there. */
    val canAdd get() = shelf == Shelf.All || shelf == Shelf.Favorites

    /** The types there is something of on the chosen shelf. */
    val types: List<ItemType>
        get() = on(shelf).map { ItemType.of(it.category) }.distinct().sorted()

    fun count(shelf: Shelf) = on(shelf).size

    /** How many items are in a vault, the archived and trashed ones too. */
    fun countIn(vaultId: String) = items.count { it.vaultId == vaultId }

    /** What is on a shelf of the chosen vault. */
    private fun on(shelf: Shelf) = items.filter { item ->
        val onShelf = when (shelf) {
            Shelf.All -> !item.trashed && !item.archived
            Shelf.Favorites -> !item.trashed && item.favorite
            Shelf.Archive -> !item.trashed && item.archived
            Shelf.Trash -> item.trashed
        }
        onShelf && (vaultId == null || item.vaultId == vaultId)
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
        if (phase == Phase.Locked) askFingerprint = true
        if (phase == Phase.Open) start { refresh() }
    }

    fun open(screen: Screen) {
        screens.add(screen)
    }

    /** Switches to one of the main screens; going back from it leads to the items. */
    fun goTo(screen: Screen) {
        while (screens.size > 1) back()
        if (screen != Screen.Items) screens.add(screen)
    }

    fun back() {
        if (screens.size > 1 && screens.removeAt(screens.lastIndex) is Screen.Edit) draft = null
    }

    /** Takes back one step of what [isNarrowed] is about. */
    fun widen() = when {
        query.isNotEmpty() -> query = ""
        type != null -> type = null
        else -> shelf = Shelf.All
    }

    private fun text(id: Int, vararg values: Any): String = app.speaking().getString(id, *values)

    fun say(text: String, undo: (() -> Unit)? = null) {
        texts.trySend(Message(text, undo))
    }

    // ── Opening ──

    fun create(name: String, password: String, thenSync: Boolean) = work {
        recoveryKey = session.use { it.create(name, password) }
        if (thenSync) open(Screen.Sync)
    }

    /** Like [work], but the lock screen says itself what went wrong. */
    private fun opening(block: suspend () -> Unit) = work {
        openProblem = null
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            openProblem = describe(e)
        }
    }

    fun unlock(password: String) = opening { session.use { it.unlock(password) } }

    fun recover(key: String, password: String) = opening { session.use { it.unlockWithRecoveryKey(key, password) } }

    fun unlockWithFingerprint(activity: FragmentActivity) = opening {
        try {
            if (session.biometrics.approve(activity, encrypt = false)) session.use { it.unlockBiometric() }
        } catch (_: GeneralSecurityException) {
            // New fingerprints were added, so Android threw the key away.
            session.use { it.disableBiometric() }
            biometricEnabled = false
            say(text(R.string.biometric_reset))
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

    fun lock() {
        askFingerprint = false
        session.lock()
    }

    fun changePassword(old: String, new: String, onEnd: (problem: String?) -> Unit) = asking(onEnd) {
        session.use { it.changePassword(old, new) }
        say(text(R.string.password_changed))
    }

    fun newRecoveryKey(password: String, onEnd: (problem: String?) -> Unit) = asking(onEnd) {
        recoveryKey = session.use { it.newRecoveryKey(password) }
    }

    /** Like [work], for a dialog that stays open when something is wrong. */
    private fun asking(onEnd: (problem: String?) -> Unit, block: suspend () -> Unit) = work {
        val problem = try {
            block()
            null
        } catch (e: VaultException) {
            describe(e)
        }
        onEnd(problem)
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
        if (item.id.isEmpty()) {
            // A new item must not be hidden by what the list is narrowed to.
            query = ""
            shelf = Shelf.All
            if (type != item.type) type = null
            if (vaultId != item["vaultId"]) vaultId = null
        }
        refresh()
        back()
    }

    fun favorite(id: String, value: Boolean) = work { mark(id, "isFavorite", value) }

    fun archive(id: String, value: Boolean) = work {
        mark(id, "isArchived", value)
        say(text(if (value) R.string.archived else R.string.unarchived)) { work { mark(id, "isArchived", !value) } }
    }

    private suspend fun mark(id: String, flag: String, value: Boolean) {
        session.use {
            val item = ItemDocument(it.itemJson(id))
            item[flag] = value
            it.saveItemJson(item.toString())
        }
        refresh()
    }

    fun trash(id: String) = leave(R.string.trashed, undo = { it.restoreItem(id) }) { it.trashItem(id) }

    fun restore(id: String) = leave(R.string.restored, undo = { it.trashItem(id) }) { it.restoreItem(id) }

    fun delete(id: String) = leave(R.string.deleted) { it.deleteItem(id) }

    /** Deletes what the trash shows, which is that of one vault when one is chosen. */
    fun emptyTrash() = work {
        val ids = on(Shelf.Trash).map { it.id }
        try {
            session.use { vault -> ids.forEach(vault::deleteItem) }
        } finally {
            refresh()
        }
        say(text(R.string.trash_emptied))
    }

    /** Does something after which the item is no longer where it was. */
    private fun leave(text: Int, undo: ((Vault) -> Unit)? = null, action: (Vault) -> Unit) = work {
        session.use(action)
        refresh()
        back()
        say(text(text), undo?.let { { work { session.use(it); refresh() } } })
    }

    fun copyTotp(id: String) = work {
        totp(id)?.let { copy(it.code, secret = true) } ?: say(text(R.string.totp_invalid))
    }

    fun copy(text: String, secret: Boolean) {
        clipboard.copy(text, secret)
        say(text(R.string.copied))
    }

    // ── Vaults ──

    /** Adds a vault and shows it, so that the next new item goes there. */
    fun addVault(name: String, onEnd: (problem: String?) -> Unit) = asking(onEnd) {
        val id = session.use { it.addVault(name) }
        refresh()
        vaultId = id
        shelf = Shelf.All
        type = null
        query = ""
        say(text(R.string.vault_added, name))
    }

    fun renameVault(id: String, name: String, onEnd: (problem: String?) -> Unit) = asking(onEnd) {
        session.use { it.renameVault(id, name) }
        refresh()
    }

    fun setDefaultVault(id: String) = work {
        session.use { it.setDefaultVault(id) }
        refresh()
    }

    fun deleteVault(id: String, onEnd: (problem: String?) -> Unit) = asking(onEnd) {
        session.use { it.deleteVault(id) }
        refresh()
        say(text(R.string.vault_deleted))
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
        // The question for the password stays, to show that something is going on.
        pendingSync = if (password.isEmpty()) null else pending.copy(problem = null)
        val preview = try {
            session.use { pending.run.preview(it, password) }
        } catch (e: VaultException) {
            if (e is VaultException.Locked) throw e
            pendingSync = pending.copy(problem = describe(e))
            return@work
        } catch (e: Exception) {
            pendingSync = null
            throw e
        }
        if (preview.changes.isEmpty()) {
            pendingSync = null
            finishSync(pending, emptyMap())
        } else {
            pendingSync = pending.copy(preview = preview)
        }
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
                if (changed == 0 && result.outgoing == 0u) text(R.string.sync_nothing)
                else text(R.string.sync_done, changed, result.outgoing.toInt()),
            )
        } finally {
            // Even when only writing the file failed, the vault may have changed.
            refresh()
        }
    }

    /** Syncs with the computer whose QR code held [ticket]. */
    fun syncWithComputer(ticket: String) = withComputer(ComputerSync.Connecting) {
        val link = connectToComputer(app, ticket)
        computer = link
        computerSync = ComputerSync.Asking(link.code())
        withContext(Dispatchers.IO) { link.waitForApproval() }
        computerSync = ComputerSync.Reading
        val preview = session.use { it.computerPreview(link) }
        if (preview.changes.isEmpty()) finishWithComputer(link, emptyMap()) else computerSync = ComputerSync.Reviewing(preview)
    }

    fun applyComputerSync(choices: Map<String, SyncChoice>) {
        val link = computer ?: return
        withComputer(ComputerSync.Finishing) { finishWithComputer(link, choices) }
    }

    private suspend fun finishWithComputer(link: ComputerLink, choices: Map<String, SyncChoice>) {
        computerSync = ComputerSync.Finishing
        val result = session.use { it.computerApply(link, choices) }
        refresh()
        try {
            withContext(Dispatchers.IO) { link.sendBack() }
        } catch (e: VaultException) {
            // Syncing again brings the computer up to date.
            hangUp()
            computerSync = ComputerSync.Failed(text(R.string.computer_sync_half))
            return
        }
        hangUp()
        computerSync = null
        val changed = (result.added + result.updated + result.deleted + result.conflicts).toInt()
        say(
            if (changed == 0 && result.outgoing == 0u) text(R.string.sync_nothing)
            else text(R.string.computer_sync_done, changed, result.outgoing.toInt()),
        )
    }

    /** Not through [work]: it takes as long as the user of the computer does. */
    private fun withComputer(first: ComputerSync, block: suspend () -> Unit) {
        computerJob?.cancel()
        computerSync = first
        computerJob = viewModelScope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                hangUp()
                computerSync = ComputerSync.Failed(describe(e))
            }
        }
    }

    /** Also closes what the dialog says at the end. */
    fun cancelComputerSync() {
        computerJob?.cancel()
        computerJob = null
        hangUp()
        computerSync = null
    }

    private fun hangUp() {
        val link = computer ?: return
        computer = null
        // It says goodbye to the computer, which is nothing for the main thread.
        thread { link.hangUp() }
    }

    override fun onCleared() = hangUp()

    fun forgetSync() = work {
        session.use { it.syncForget() }
        refresh()
    }

    // ──

    private suspend fun refresh() {
        read { Triple(it.vaults(), it.items(), it.syncLocation()) }?.let { (vaults, items, location) ->
            this.vaults = vaults
            // By the rules of the language: `Đ` comes after `D`, not after `Z`.
            this.items = items.sortedWith(compareBy(Collator.getInstance()) { it.title.trim() })
            syncLocation = location
            if (vaults.none { it.id == vaultId }) vaultId = null
            // Its chip went away with the last item of the type.
            if (type !in types) type = null
        }
    }

    private suspend fun show() {
        refresh()
        askFingerprint = true
        phase = Phase.Open
    }

    private fun hide() {
        if (phase != Phase.Open) return
        phase = Phase.Locked
        openProblem = null
        items = emptyList()
        vaults = emptyList()
        syncLocation = null
        pendingSync = null
        cancelComputerSync()
        draft = null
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
        is VaultException.Locked -> text(R.string.error_locked)
        is VaultException.WrongPassword -> text(R.string.error_wrong_password)
        is SyncFileChanged -> text(R.string.error_sync_changed)
        is IOException, is SecurityException -> text(R.string.error_file, error.message.orEmpty())
        is VaultException.NotFound -> translate(error.detail)
        is VaultException.Conflict -> translate(error.detail)
        is VaultException.Invalid -> translate(error.detail)
        is VaultException.Failed -> translate(error.detail)
        else -> error.message ?: error.javaClass.simpleName
    }

    /** The core explains itself in English. What a user can run into is said in their language. */
    private fun translate(detail: String): String = when {
        // Such as after too many wrong fingers, when Android takes the PIN instead: that does not open the key.
        "Android Keystore" in detail -> text(R.string.error_fingerprint)
        detail == "The sync file is empty" -> text(R.string.error_sync_empty)
        detail.startsWith("This is not a Secure Vault Manager") -> text(R.string.error_sync_other_file)
        detail == "Corrupted SVM backup" || detail == "Invalid KDF parameters in backup" -> text(R.string.error_sync_damaged)
        detail.startsWith("Password is required") || detail == "The sync file needs a password" -> text(R.string.error_sync_password)
        detail.startsWith("This backup is encrypted for a recipient") -> text(R.string.error_sync_recipient)
        detail == "The other device could not be reached." -> text(R.string.error_computer_unreachable)
        detail == "The connection to the other device was lost." -> text(R.string.error_computer_lost)
        detail == "The computer refused the sync." -> text(R.string.error_computer_refused)
        else -> text(R.string.error_other, detail)
    }

    companion object {
        fun matches(item: ItemSummary, query: String): Boolean {
            val words = plain(query).split(' ').filter(String::isNotEmpty)
            if (words.isEmpty()) return true
            val text = plain("${item.title}\n${item.username}\n${item.website}")
            return words.all { it in text }
        }
    }
}
