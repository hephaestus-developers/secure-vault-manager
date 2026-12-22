package io.github.hephaestus.svm.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE
import android.view.autofill.AutofillManager
import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.hephaestus.svm.BuildConfig
import io.github.hephaestus.svm.Language
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.autofill.Chrome
import io.github.hephaestus.svm.protect
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun SettingsScreen(model: AppModel, activity: FragmentActivity) {
    val settings = model.settings
    var lockAfter by remember { mutableStateOf(settings.lockAfterMinutes) }
    var clearAfter by remember { mutableStateOf(settings.clearClipboardSeconds) }
    var screenshots by remember { mutableStateOf(settings.allowScreenshots) }
    var changing by remember { mutableStateOf(false) }
    var replacing by remember { mutableStateOf(false) }
    val autofill = remember { activity.getSystemService(AutofillManager::class.java) }
    var isAutofill by remember { mutableStateOf(false) }
    var isShutOut by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    // The user comes back from the system settings with a new answer.
    LifecycleResumeEffect(Unit) {
        isAutofill = autofill?.hasEnabledAutofillServices() == true
        scope.launch { isShutOut = withContext(Dispatchers.IO) { Chrome.keepsOthersOut(activity) } }
        onPauseOrDispose {}
    }
    MainScreen(model, topBar = { TopBar(stringResource(R.string.settings)) }) { space ->
        Column(
            Modifier.padding(space).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            Section(stringResource(R.string.general)) {
                LinkRow(R.drawable.ic_lock, stringResource(R.string.vaults), model.vaults.joinToString { it.name }) { model.open(Screen.Vaults) }
                Pick(R.drawable.ic_language, stringResource(R.string.language), Language.entries, Language.of(activity), { languageName(it) }) {
                    Language.choose(activity, it)
                }
            }
            Section(stringResource(R.string.unlocking)) {
                val available = remember { model.session.biometrics.isAvailable() }
                SwitchRow(
                    R.drawable.ic_fingerprint,
                    stringResource(R.string.use_fingerprint),
                    model.biometricEnabled,
                    if (available) null else stringResource(R.string.no_fingerprint_text),
                    (available || model.biometricEnabled) && !model.busy,
                ) { model.setFingerprint(activity, it) }
                Pick(R.drawable.ic_clock, stringResource(R.string.lock_after), listOf(0, 1, 5, 15, 60), lockAfter, { minutes(it) }) {
                    settings.lockAfterMinutes = it
                    lockAfter = it
                }
                LinkRow(R.drawable.ic_login, stringResource(R.string.change_password)) { changing = true }
                LinkRow(R.drawable.ic_restore, stringResource(R.string.new_recovery_key), stringResource(R.string.new_recovery_key_hint)) { replacing = true }
            }
            Section(stringResource(R.string.autofill)) {
                SwitchRow(
                    R.drawable.ic_edit,
                    stringResource(R.string.autofill_use),
                    isAutofill,
                    enabled = autofill?.isAutofillSupported == true,
                ) { on ->
                    if (on) {
                        model.session.expectResult()
                        try {
                            activity.startActivity(Intent(ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:${activity.packageName}")))
                        } catch (_: ActivityNotFoundException) {
                            model.say(activity.getString(R.string.autofill_unavailable))
                        }
                    } else {
                        autofill?.disableAutofillServices()
                        isAutofill = false
                    }
                }
                if (isAutofill && isShutOut) {
                    LinkRow(R.drawable.ic_external_link, stringResource(R.string.autofill_chrome), stringResource(R.string.autofill_chrome_text)) {
                        model.session.expectResult()
                        try {
                            activity.startActivity(Chrome.settings())
                        } catch (_: ActivityNotFoundException) {
                            model.say(activity.getString(R.string.autofill_chrome_text))
                        }
                    }
                }
            }
            Section(stringResource(R.string.privacy)) {
                Pick(R.drawable.ic_copy, stringResource(R.string.clear_clipboard), listOf(15, 45, 90, 0), clearAfter, { if (it == 0) stringResource(R.string.never) else stringResource(R.string.seconds, it) }) {
                    settings.clearClipboardSeconds = it
                    clearAfter = it
                }
                SwitchRow(R.drawable.ic_screenshot, stringResource(R.string.allow_screenshots), screenshots) {
                    settings.allowScreenshots = it
                    screenshots = it
                    activity.protect(settings)
                }
            }
            Text(
                stringResource(R.string.about, BuildConfig.VERSION_NAME),
                Modifier.fillMaxWidth(),
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    if (changing) ChangePasswordDialog(model) { changing = false }
    if (replacing) RecoveryKeyDialog(model) { replacing = false }
}

/** Each in its own words, for those who cannot read the current one. */
@Composable
private fun languageName(language: Language) = when (language) {
    Language.System -> stringResource(R.string.language_system)
    Language.English -> "English"
    Language.Vietnamese -> "Tiếng Việt"
}

@Composable
private fun minutes(value: Int) = if (value == 0) stringResource(R.string.at_once) else stringResource(R.string.minutes, value)

@Composable
private fun <T> Pick(
    @DrawableRes icon: Int,
    label: String,
    options: List<T>,
    chosen: T,
    name: @Composable (T) -> String,
    onChoose: (T) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    LinkRow(icon, label, name(chosen)) { open = true }
    if (open) ChoiceSheet(label, options, chosen, name, onChoose) { open = false }
}

@Composable
private fun ChangePasswordDialog(model: AppModel, onDismiss: () -> Unit) {
    var old by remember { mutableStateOf("") }
    var new by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    FormDialog(
        stringResource(R.string.change_password),
        stringResource(R.string.change),
        ready = old.isNotEmpty() && new.isNotEmpty() && new == repeated,
        busy = model.busy,
        onConfirm = { model.changePassword(old, new) { if (it == null) onDismiss() else problem = it } },
        onDismiss = onDismiss,
    ) {
        Text(stringResource(R.string.change_password_text))
        SecretInput(old, { old = it; problem = null }, stringResource(R.string.current_password), error = problem)
        SecretInput(new, { new = it }, stringResource(R.string.new_master_password))
        if (new.isNotEmpty()) Strength(new)
        SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(new, repeated))
    }
}

/** For a lost recovery key: it cannot be shown again, only replaced. */
@Composable
private fun RecoveryKeyDialog(model: AppModel, onDismiss: () -> Unit) {
    var problem by remember { mutableStateOf<String?>(null) }
    PasswordDialog(
        stringResource(R.string.new_recovery_key),
        stringResource(R.string.new_recovery_key_text),
        label = stringResource(R.string.master_password),
        problem = problem,
        busy = model.busy,
        onConfirm = { password ->
            problem = null
            model.newRecoveryKey(password) { if (it == null) onDismiss() else problem = it }
        },
        onDismiss = onDismiss,
    )
}
