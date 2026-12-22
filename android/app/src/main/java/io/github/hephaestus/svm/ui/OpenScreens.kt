package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.fragment.app.FragmentActivity
import io.github.hephaestus.svm.R
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.flow.first
import uniffi.svm_mobile.passwordStrength

/** The column of the screens before the vault is open, under the dial of a vault door. */
@Composable
private fun Front(title: String, text: String, content: @Composable ColumnScope.() -> Unit) = Box(Modifier.fillMaxSize()) {
    val scroll = rememberScrollState()
    Dial(Modifier.fillMaxSize().graphicsLayer { translationY = -scroll.value.toFloat() })
    Column(
        Modifier.fillMaxSize().imePadding().verticalScroll(scroll).safeDrawingPadding().padding(horizontal = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.height(DIAL * 2), contentAlignment = Alignment.Center) {
            Image(painterResource(R.drawable.app_logo), null, Modifier.size(116.dp))
        }
        Column(
            Modifier.widthIn(max = 440.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
            Text(text, Modifier.padding(bottom = 10.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            content()
        }
    }
}

/** Half the height of the picture, from the status bar to the title. */
private val DIAL = 128.dp

/** Rings and ticks around the logo, fading towards the edges. */
@Composable
private fun Dial(modifier: Modifier) {
    val color = MaterialTheme.colorScheme.primary
    val top = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding()
    Canvas(modifier) {
        val middle = Offset(size.width / 2, (top + DIAL).toPx())
        drawCircle(Brush.radialGradient(listOf(color.copy(alpha = 0.22f), color.copy(alpha = 0f)), middle, 300.dp.toPx()), 300.dp.toPx(), middle)
        for ((radius, alpha) in listOf(84 to 0.34f, 150 to 0.16f, 216 to 0.08f)) {
            drawCircle(color.copy(alpha = alpha), radius.dp.toPx(), middle, style = Stroke(1.dp.toPx()))
        }
        for (tick in 0 until 60) {
            val angle = tick * PI.toFloat() / 30
            val direction = Offset(sin(angle), -cos(angle))
            val long = tick % 5 == 0
            drawLine(
                color.copy(alpha = if (long) 0.6f else 0.28f),
                middle + direction * 94.dp.toPx(),
                middle + direction * (if (long) 106 else 101).dp.toPx(),
                (if (long) 2.dp else 1.dp).toPx(),
                StrokeCap.Round,
            )
        }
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
        Input(name, { name = it }, stringResource(R.string.vault_name), options = KeyboardOptions(imeAction = ImeAction.Next))
        SecretInput(password, { password = it }, stringResource(R.string.master_password))
        if (password.isNotEmpty()) Strength(password)
        SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
        BigButton(stringResource(R.string.create_vault), ready, model.busy) { model.create(name.trim(), password, thenSync = false) }
        SideButton(stringResource(R.string.create_and_sync), ready && !model.busy) { model.create(name.trim(), password, thenSync = true) }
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
    val filled by animateFloatAsState(percent.coerceIn(6, 100) / 100f, label = "strength")
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f).height(6.dp).clip(CircleShape).background(MaterialTheme.colorScheme.outlineVariant)) {
            Box(Modifier.fillMaxWidth(filled).fillMaxHeight().clip(CircleShape).background(color))
        }
        Text(stringResource(label), color = color, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
fun RecoveryKeyScreen(key: String, model: AppModel, activity: FragmentActivity) {
    // Closing the app would lose the key.
    BackHandler { activity.moveTaskToBack(true) }
    var saved by remember { mutableStateOf(false) }
    Front(stringResource(R.string.recovery_key), stringResource(R.string.recovery_key_text)) {
        Section {
            Text(
                key,
                Modifier.fillMaxWidth().tile().padding(20.dp),
                fontFamily = Mono,
                fontWeight = FontWeight.Medium,
                style = MaterialTheme.typography.titleMedium,
                lineHeight = 30.sp,
                textAlign = TextAlign.Center,
            )
        }
        SideButton(stringResource(R.string.copy), icon = R.drawable.ic_copy) { model.copy(key, secret = true) }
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

/** The lock screen: the [door] with the password panel on it. */
@Composable
fun UnlockScreen(model: AppModel, activity: FragmentActivity, door: Door, reason: String? = null) {
    var recovering by rememberSaveable { mutableStateOf(false) }
    if (recovering) {
        RecoverScreen(model, door) {
            model.openProblem = null
            recovering = false
        }
        return
    }
    var password by remember { mutableStateOf("") }
    val unlock = {
        if (password.isNotEmpty()) model.unlock(password)
    }
    // Ask for the fingerprint at once, but only once each time the app is opened.
    LaunchedEffect(model.asksFingerprint) {
        if (model.asksFingerprint) {
            // Not over the door while it closes.
            snapshotFlow { door.isClosed }.first { it }
            model.askFingerprint = false
            model.unlockWithFingerprint(activity)
        }
    }
    DoorFront(door, stringResource(R.string.unlock_title), reason ?: stringResource(R.string.unlock_text), model.openProblem != null) {
        SecretInput(password, { password = it; model.openProblem = null }, stringResource(R.string.master_password), error = model.openProblem, onDone = unlock)
        BigButton(stringResource(R.string.unlock), password.isNotEmpty(), model.busy, onClick = unlock)
        if (model.biometricEnabled) {
            SideButton(stringResource(R.string.use_fingerprint), !model.busy, icon = R.drawable.ic_fingerprint) { model.unlockWithFingerprint(activity) }
        }
        TextButton({ model.openProblem = null; recovering = true }, enabled = !model.busy) { Text(stringResource(R.string.forgot_password)) }
    }
}

@Composable
private fun RecoverScreen(model: AppModel, door: Door, onBack: () -> Unit) {
    var key by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    BackHandler(onBack = onBack)
    // More fields: a smaller lock.
    DoorFront(door, stringResource(R.string.recover_title), stringResource(R.string.recover_text), model.openProblem != null, radius = 48.dp) {
        Input(
            key,
            { key = it; model.openProblem = null },
            stringResource(R.string.recovery_key),
            singleLine = false,
            mono = true,
            error = model.openProblem,
            options = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false),
        )
        SecretInput(password, { password = it }, stringResource(R.string.new_master_password))
        SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
        BigButton(stringResource(R.string.unlock), key.isNotBlank() && password.isNotEmpty() && password == repeated, model.busy) {
            model.recover(key, password)
        }
        TextButton(onBack, enabled = !model.busy) { Text(stringResource(R.string.cancel)) }
    }
}
