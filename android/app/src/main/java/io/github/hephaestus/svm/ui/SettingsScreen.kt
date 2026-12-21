package io.github.hephaestus.svm.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE
import android.view.autofill.AutofillManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.hephaestus.svm.BuildConfig
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.protect

@Composable
fun SettingsScreen(model: AppModel, activity: FragmentActivity) {
    val settings = model.settings
    var lockAfter by remember { mutableStateOf(settings.lockAfterMinutes) }
    var clearAfter by remember { mutableStateOf(settings.clearClipboardSeconds) }
    var screenshots by remember { mutableStateOf(settings.allowScreenshots) }
    var changing by remember { mutableStateOf(false) }
    val autofill = remember { activity.getSystemService(AutofillManager::class.java) }
    var isAutofill by remember { mutableStateOf(false) }
    // The user comes back from the system settings with a new answer.
    LifecycleResumeEffect(Unit) {
        isAutofill = autofill?.hasEnabledAutofillServices() == true
        onPauseOrDispose {}
    }
    Scaffold(topBar = { TopBar(stringResource(R.string.settings), model::back) }) { space ->
        Column(
            Modifier.padding(space).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Section(stringResource(R.string.unlocking)) {
                val available = remember { model.session.biometrics.isAvailable() }
                Box(Modifier.padding(16.dp)) {
                    Toggle(stringResource(if (available) R.string.use_fingerprint else R.string.no_fingerprint), model.biometricEnabled, (available || model.biometricEnabled) && !model.busy) {
                        model.setFingerprint(activity, it)
                    }
                }
                Pick(stringResource(R.string.lock_after), listOf(0, 1, 5, 15, 60), lockAfter, { minutes(it) }) {
                    settings.lockAfterMinutes = it
                    lockAfter = it
                }
                Line(stringResource(R.string.change_password)) { changing = true }
            }
            Section(stringResource(R.string.autofill)) {
                Box(Modifier.padding(16.dp)) {
                    Toggle(stringResource(R.string.autofill_use), isAutofill, autofill?.isAutofillSupported == true) { on ->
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
                }
            }
            Section(stringResource(R.string.privacy)) {
                Pick(stringResource(R.string.clear_clipboard), listOf(15, 45, 90, 0), clearAfter, { if (it == 0) stringResource(R.string.never) else stringResource(R.string.seconds, it) }) {
                    settings.clearClipboardSeconds = it
                    clearAfter = it
                }
                Box(Modifier.padding(16.dp)) {
                    Toggle(stringResource(R.string.allow_screenshots), screenshots) {
                        settings.allowScreenshots = it
                        screenshots = it
                        activity.protect(settings)
                    }
                }
            }
            Text(
                stringResource(R.string.about, BuildConfig.VERSION_NAME),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    if (changing) ChangePasswordDialog(model::changePassword) { changing = false }
}

@Composable
private fun minutes(value: Int) = if (value == 0) stringResource(R.string.at_once) else stringResource(R.string.minutes, value)

@Composable
private fun Line(label: String, value: String? = null, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onClick).padding(16.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Text(label, Modifier.weight(1f))
    if (value != null) Text(value, color = MaterialTheme.colorScheme.primary)
}

@Composable
private fun Pick(label: String, options: List<Int>, chosen: Int, name: @Composable (Int) -> String, onChoose: (Int) -> Unit) = Box {
    var open by remember { mutableStateOf(false) }
    Line(label, name(chosen)) { open = true }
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
private fun ChangePasswordDialog(onChange: (String, String) -> Unit, onDismiss: () -> Unit) {
    var old by remember { mutableStateOf("") }
    var new by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.change_password)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.change_password_text))
                SecretInput(old, { old = it }, stringResource(R.string.current_password))
                SecretInput(new, { new = it }, stringResource(R.string.new_master_password))
                if (new.isNotEmpty()) Strength(new)
                SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(new, repeated))
            }
        },
        confirmButton = {
            TextButton({ onChange(old, new); onDismiss() }, enabled = old.isNotEmpty() && new.isNotEmpty() && new == repeated) {
                Text(stringResource(R.string.change))
            }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
