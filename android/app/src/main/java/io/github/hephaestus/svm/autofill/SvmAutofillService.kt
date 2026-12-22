package io.github.hephaestus.svm.autofill

import android.content.pm.PackageManager
import android.os.Build
import android.os.CancellationSignal
import android.service.autofill.AutofillService
import android.service.autofill.FillCallback
import android.service.autofill.FillRequest
import android.service.autofill.SaveCallback
import android.service.autofill.SaveRequest
import io.github.hephaestus.svm.App
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.speaking
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import uniffi.svm_mobile.VaultException

class SvmAutofillService : AutofillService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val session get() = (application as App).session

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    override fun onFillRequest(request: FillRequest, cancelled: CancellationSignal, callback: FillCallback) {
        val screen = readScreen(request.fillContexts.last().structure)
        if (screen == null || isOffLimits(screen.app)) {
            callback.onSuccess(null)
            return
        }
        val answers = Answers(speaking(), if (Build.VERSION.SDK_INT >= 30) KeyboardRows.of(speaking(), request.inlineSuggestionsRequest) else null)
        val job = scope.launch {
            val response = try {
                session.use {
                    when {
                        !it.exists() -> null
                        it.isUnlocked() -> answers.logins(it, screen)
                        else -> answers.locked(screen)
                    }
                }
            } catch (_: VaultException) {
                null
            }
            callback.onSuccess(response)
        }
        cancelled.setOnCancelListener { job.cancel() }
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) {
        // A login may take two pages: the name on the first, the password on the second.
        val screens = request.fillContexts.mapNotNull { readScreen(it.structure) }
        val last = screens.lastOrNull { it.form.password?.value.orEmpty().isNotEmpty() }
        if (last == null || Build.VERSION.SDK_INT < 28) {
            callback.onFailure(speaking().getString(R.string.autofill_save_failed))
            return
        }
        val username = screens.filter { it.form.origin == last.form.origin && it.app == last.app }
            .mapNotNull { it.form.username?.value }.lastOrNull(String::isNotEmpty).orEmpty()
        AutofillActivity.toSave = NewLogin(username, last.form.password!!.value)
        callback.onSuccess(AutofillActivity.sender(this, AutofillActivity.SAVE, last))
    }

    /**
     * This app, and Android itself: its settings ask for the PIN of the phone, which must
     * not end up in the vault. Phone makers rename those apps but sign them like the system.
     */
    private fun isOffLimits(app: String) =
        app == packageName || app in SYSTEM ||
            packageManager.checkSignatures("android", app) == PackageManager.SIGNATURE_MATCH
}

private val SYSTEM = setOf("android", "com.android.settings", "com.android.systemui")

/** A login the user just typed, waiting to be saved. Never leaves this process. */
class NewLogin(val username: String, val password: String)
