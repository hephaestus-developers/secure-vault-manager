package io.github.hephaestus.svm.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.passwordStrength

/** The centred column of the screens before the vault is open. */
@Composable
private fun Front(title: String, text: String, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).safeDrawingPadding().padding(24.dp),
    verticalArrangement = Arrangement.Center,
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    Column(
        Modifier.widthIn(max = 420.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.size(140.dp))
        Text(title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        content()
    }
}

@Composable
fun SetupScreen(model: AppModel) {
    val defaultName = stringResource(R.string.default_vault_name)
    var name by rememberSaveable { mutableStateOf(defaultName) }
    var password by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    val ready = password.isNotEmpty() && password == repeated && name.isNotBlank()
    Front(stringResource(R.string.setup_title), stringResource(R.string.setup_text)) {
        OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.vault_name)) }, singleLine = true)
        SecretInput(password, { password = it }, stringResource(R.string.master_password))
        if (password.isNotEmpty()) Strength(password)
        SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
        BigButton(stringResource(R.string.create_vault), ready, model.busy) { model.create(name.trim(), password, thenSync = false) }
        OutlinedButton({ model.create(name.trim(), password, thenSync = true) }, Modifier.fillMaxWidth(), enabled = ready && !model.busy) {
            Text(stringResource(R.string.create_and_sync))
        }
    }
}

@Composable
fun Strength(password: String) {
    val percent = remember(password) { passwordStrength(password).toInt() }
    val (label, color) = when {
        percent < 40 -> R.string.strength_weak to MaterialTheme.colorScheme.error
        percent < 70 -> R.string.strength_fair to MaterialTheme.colorScheme.tertiary
        else -> R.string.strength_strong to MaterialTheme.colorScheme.primary
    }
    Text(stringResource(label), Modifier.fillMaxWidth(), color = color, style = MaterialTheme.typography.bodySmall)
}

@Composable
fun RecoveryKeyScreen(key: String, model: AppModel) {
    var saved by remember { mutableStateOf(false) }
    Front(stringResource(R.string.recovery_key), stringResource(R.string.recovery_key_text)) {
        Section { Text(key, Modifier.padding(16.dp).fillMaxWidth(), fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center) }
        TextButton({ model.copy(key, secret = true) }) { Text(stringResource(R.string.copy)) }
        Row(
            Modifier.fillMaxWidth().toggleable(saved, role = Role.Checkbox, onValueChange = { saved = it }).heightIn(min = 48.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(saved, null)
            Text(stringResource(R.string.recovery_key_saved))
        }
        BigButton(stringResource(R.string.continue_), saved, false) { model.recoveryKey = null }
    }
}

@Composable
fun UnlockScreen(model: AppModel, activity: FragmentActivity, reason: String? = null) {
    var recovering by rememberSaveable { mutableStateOf(false) }
    if (recovering) {
        RecoverScreen(model) { recovering = false }
        return
    }
    var password by remember { mutableStateOf("") }
    val unlock = {
        if (password.isNotEmpty()) model.unlock(password)
    }
    // Ask for the fingerprint at once, but only the first time.
    var asked by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(model.biometricEnabled) {
        if (model.biometricEnabled && !asked) {
            asked = true
            model.unlockWithFingerprint(activity)
        }
    }
    Front(stringResource(R.string.unlock_title), reason ?: stringResource(R.string.unlock_text)) {
        SecretInput(password, { password = it }, stringResource(R.string.master_password), onDone = unlock)
        BigButton(stringResource(R.string.unlock), password.isNotEmpty(), model.busy, onClick = unlock)
        if (model.biometricEnabled) {
            OutlinedButton({ model.unlockWithFingerprint(activity) }, Modifier.fillMaxWidth(), enabled = !model.busy) {
                SvmIcon(R.drawable.ic_fingerprint, tint = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.use_fingerprint), Modifier.padding(start = 8.dp))
            }
        }
        TextButton({ recovering = true }) { Text(stringResource(R.string.forgot_password)) }
    }
}

@Composable
private fun RecoverScreen(model: AppModel, onBack: () -> Unit) {
    var key by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    androidx.activity.compose.BackHandler(onBack = onBack)
    Front(stringResource(R.string.recover_title), stringResource(R.string.recover_text)) {
        OutlinedTextField(
            key,
            { key = it },
            Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.recovery_key)) },
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false),
        )
        SecretInput(password, { password = it }, stringResource(R.string.new_master_password))
        SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
        BigButton(stringResource(R.string.unlock), key.isNotBlank() && password.isNotEmpty() && password == repeated, model.busy) {
            model.recover(key, password)
        }
        TextButton(onBack) { Text(stringResource(R.string.cancel)) }
    }
}
