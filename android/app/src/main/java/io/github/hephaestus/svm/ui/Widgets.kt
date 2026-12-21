package io.github.hephaestus.svm.ui

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R

@Composable
fun SvmIcon(@DrawableRes icon: Int, @StringRes description: Int? = null, modifier: Modifier = Modifier, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) =
    Icon(painterResource(icon), description?.let { stringResource(it) }, modifier.size(22.dp), tint)

@Composable
fun IconAction(@DrawableRes icon: Int, @StringRes description: Int, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant, onClick: () -> Unit) =
    IconButton(onClick) { SvmIcon(icon, description, tint = tint) }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TopBar(title: String, onBack: (() -> Unit)? = null, actions: @Composable RowScope.() -> Unit = {}) = TopAppBar(
    title = { Text(title, maxLines = 1, style = MaterialTheme.typography.titleLarge) },
    navigationIcon = { if (onBack != null) IconAction(R.drawable.ic_back, R.string.back, onClick = onBack) },
    actions = actions,
)

@Composable
fun TypeIcon(type: ItemType) {
    val color = categoryColor(type.color)
    Box(
        Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)).background(color.copy(alpha = 0.12f)),
        contentAlignment = Alignment.Center,
    ) { SvmIcon(type.icon, tint = color) }
}

/** A titled group of rows or controls. */
@Composable
fun Section(title: String? = null, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) = Column(modifier) {
    if (title != null) {
        Text(
            title,
            Modifier.padding(start = 4.dp, bottom = 6.dp),
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    Card(
        Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        content = content,
    )
}

@Composable
fun SecretInput(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    number: Boolean = false,
    lines: Boolean = false,
    error: String? = null,
    onDone: (() -> Unit)? = null,
    action: @Composable () -> Unit = {},
) {
    var shown by remember { mutableStateOf(false) }
    val masked = !shown && !lines
    OutlinedTextField(
        value,
        onChange,
        modifier.fillMaxWidth(),
        label = { Text(label) },
        singleLine = !lines,
        minLines = if (lines) 3 else 1,
        isError = error != null,
        supportingText = error?.let { { Text(it) } },
        visualTransformation = if (masked) PasswordVisualTransformation() else VisualTransformation.None,
        // Tells keyboards not to learn what is typed.
        keyboardOptions = KeyboardOptions(
            autoCorrectEnabled = false,
            keyboardType = if (number) KeyboardType.NumberPassword else KeyboardType.Password,
            imeAction = if (lines) ImeAction.Default else if (onDone != null) ImeAction.Done else ImeAction.Next,
        ),
        keyboardActions = KeyboardActions(onDone = { onDone?.invoke() }),
        trailingIcon = {
            androidx.compose.foundation.layout.Row {
                action()
                if (!lines) {
                    IconAction(
                        if (shown) R.drawable.ic_eye_off else R.drawable.ic_eye,
                        if (shown) R.string.hide else R.string.show,
                    ) { shown = !shown }
                }
            }
        },
    )
}

/** The main button of a screen; shows that work is going on. */
@Composable
fun BigButton(text: String, enabled: Boolean, busy: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) = Button(
    onClick,
    modifier.fillMaxWidth().heightIn(min = 48.dp),
    enabled = enabled && !busy,
) {
    if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(text)
}

@Composable
fun Notice(text: String, warning: Boolean = false) {
    val colors = MaterialTheme.colorScheme
    Text(
        text,
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(if (warning) colors.tertiaryContainer else colors.primaryContainer)
            .padding(12.dp),
        color = if (warning) colors.onTertiaryContainer else colors.onPrimaryContainer,
        style = MaterialTheme.typography.bodyMedium,
    )
}

@Composable
fun ConfirmDialog(title: String, text: String, confirm: String, danger: Boolean = false, onConfirm: () -> Unit, onDismiss: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(title) },
    text = { Text(text) },
    confirmButton = {
        TextButton({ onDismiss(); onConfirm() }) {
            Text(confirm, color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary)
        }
    },
    dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
)

/** Asks for a password, twice when it is a new one. */
@Composable
fun PasswordDialog(title: String, text: String, isNew: Boolean, onConfirm: (String) -> Unit, onDismiss: () -> Unit) {
    var password by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    val ready = password.isNotEmpty() && (!isNew || password == repeated)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(text)
                SecretInput(password, { password = it }, stringResource(R.string.password))
                if (isNew) SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
            }
        },
        confirmButton = { TextButton({ onConfirm(password) }, enabled = ready) { Text(stringResource(R.string.continue_)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
fun mismatch(password: String, repeated: String): String? =
    if (repeated.isNotEmpty() && !password.startsWith(repeated)) stringResource(R.string.passwords_differ) else null
