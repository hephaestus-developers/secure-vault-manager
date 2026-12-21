package io.github.hephaestus.svm

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.svm_mobile.Vault

/**
 * The one open vault of the app, shared by its screens and the autofill service.
 *
 * Every call goes through [use], which runs them one at a time away from the main thread.
 */
class Session(context: Context) {
    val settings = Settings(context)
    val biometrics = BiometricKeyStore(context)

    private val vault by lazy {
        Vault(context.filesDir.resolve("vault").path, biometrics)
    }
    private val worker = Dispatchers.IO.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val timer = Handler(Looper.getMainLooper())
    private val lockLater = Runnable { lock() }
    private val state = MutableStateFlow(false)

    /** When the app left the screen (elapsed time), or `null` while it is on it. */
    @Volatile
    private var hiddenAt: Long? = SystemClock.elapsedRealtime()

    /** While a file picker or another part of the system that we opened is in front. */
    @Volatile
    private var awaitingResult = false

    /** Whether the vault is open. */
    val unlocked: StateFlow<Boolean> = state

    /** Runs [work] with the vault, which is locked first if its time is over. */
    suspend fun <T> use(work: (Vault) -> T): T = withContext(worker) {
        if (isOver()) vault.lock()
        try {
            work(vault)
        } finally {
            state.value = vault.isUnlocked()
        }
    }

    fun lock() {
        timer.removeCallbacks(lockLater)
        scope.launch { use { it.lock() } }
    }

    /** The next trip out of the app is part of what the user is doing in it. */
    fun expectResult() {
        awaitingResult = true
    }

    fun onShown() {
        timer.removeCallbacks(lockLater)
        val over = isOver()
        hiddenAt = null
        awaitingResult = false
        if (over) lock()
    }

    fun onHidden() {
        hiddenAt = SystemClock.elapsedRealtime()
        timer.removeCallbacks(lockLater)
        timer.postDelayed(lockLater, timeout())
    }

    private fun timeout(): Long {
        val chosen = settings.lockAfterMinutes * 60_000L
        return if (awaitingResult) maxOf(chosen, RESULT_TIME) else maxOf(chosen, GRACE)
    }

    /** The timer alone is not enough: it stands still while the phone sleeps. */
    private fun isOver(): Boolean {
        val since = hiddenAt ?: return false
        return SystemClock.elapsedRealtime() - since > timeout()
    }

    private companion object {
        /** Long enough to turn the phone or hand over to our own autofill screen. */
        const val GRACE = 2_000L
        const val RESULT_TIME = 120_000L
    }
}
