package io.github.hephaestus.svm.ui

import android.text.format.DateUtils
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R

/** Whether there is little height, as on a phone lying on its side. */
@Composable
fun isShort() = LocalConfiguration.current.screenHeightDp < 480

/** The place a `Scaffold` leaves for its content, less the keyboard. */
fun Modifier.inside(space: PaddingValues) = padding(space).consumeWindowInsets(space).imePadding()

/** How long ago [time] was, for the middle of a sentence. */
@Composable
fun ago(time: Long): String =
    if (System.currentTimeMillis() - time < DateUtils.MINUTE_IN_MILLIS) stringResource(R.string.just_now)
    else DateUtils.getRelativeTimeSpanString(time).toString()

/** Puts [separator] in front of the digits [before] says, only for the eye. */
class Grouped(private val separator: String, private val before: (Int) -> Boolean) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        if (!text.all(Char::isDigit)) return TransformedText(text, OffsetMapping.Identity)
        // Where each digit ends up, and the end.
        val places = IntArray(text.length + 1)
        val shown = buildString {
            text.forEachIndexed { index, digit ->
                if (index > 0 && before(index)) append(separator)
                places[index] = length
                append(digit)
            }
            places[text.length] = length
        }
        return TransformedText(
            AnnotatedString(shown),
            object : OffsetMapping {
                override fun originalToTransformed(offset: Int) = places[offset]
                override fun transformedToOriginal(offset: Int) = places.indexOfFirst { it >= offset }.coerceAtLeast(0)
            },
        )
    }
}

val CardNumber = Grouped(" ") { it % 4 == 0 }
val Expiry = Grouped("/") { it == 2 }

/** Corners that grow with the size of a badge. */
private val RoundedShare = RoundedCornerShape(24)

@Composable
fun SvmIcon(@DrawableRes icon: Int, @StringRes description: Int? = null, modifier: Modifier = Modifier, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) =
    Icon(painterResource(icon), description?.let { stringResource(it) }, modifier.size(22.dp), tint)

@Composable
fun IconAction(@DrawableRes icon: Int, @StringRes description: Int, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant, onClick: () -> Unit) =
    IconButton(onClick) { SvmIcon(icon, description, tint = tint) }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TopBar(title: String, onBack: (() -> Unit)? = null, actions: @Composable RowScope.() -> Unit = {}) = TopAppBar(
    title = {
        // Screens without a way back are the main ones and get the large title.
        val style = if (onBack == null) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.titleLarge
        Text(title, Modifier.semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)
    },
    navigationIcon = { if (onBack != null) IconAction(R.drawable.ic_back, R.string.back, MaterialTheme.colorScheme.onSurface, onBack) },
    actions = actions,
    colors = TopAppBarDefaults.topAppBarColors(
        containerColor = MaterialTheme.colorScheme.background,
        scrolledContainerColor = MaterialTheme.colorScheme.background,
    ),
)

/** A little of [color], on that of a row so that it looks the same on the grey background. */
@Composable
private fun Modifier.tint(color: Color) = tile().background(color.copy(alpha = 0.13f))

/** An icon on a soft square of its colour. */
@Composable
fun Badge(@DrawableRes icon: Int, color: Color = MaterialTheme.colorScheme.primary, size: Dp = 40.dp) = Box(
    Modifier.size(size).clip(RoundedShare).tint(color),
    contentAlignment = Alignment.Center,
) { SvmIcon(icon, modifier = Modifier.size(size / 2), tint = color) }

@Composable
fun TypeIcon(type: ItemType, size: Dp = 44.dp) = Badge(type.icon, categoryColor(type.color), size)

/** The sign of one item: the first letter of a login, so that they can be told apart, or the icon of its type. */
@Composable
fun ItemIcon(type: ItemType, title: String, size: Dp = 44.dp) {
    val letter = title.firstOrNull { it.isLetterOrDigit() }
    if (type != ItemType.Login || letter == null) {
        TypeIcon(type, size)
        return
    }
    val color = categoryColor(title.trim().lowercase().hashCode().mod(CATEGORY_COLORS))
    Box(Modifier.size(size).clip(RoundedShare).tint(color), contentAlignment = Alignment.Center) {
        val scale = MaterialTheme.typography.titleLarge
        Text(letter.uppercase(), color = color, style = if (size > 56.dp) scale.copy(fontSize = scale.fontSize * 1.5f) else scale)
    }
}

/** The thin line around and between things on the background. */
@Composable
fun hairline() = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant)

/** The line around what can be typed in or chosen from. */
@Composable
fun fieldLine() = BorderStroke(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = 0.45f))

@Composable
fun focusLine() = BorderStroke(2.dp, MaterialTheme.colorScheme.primary)

/** One row of a group that is not a [Section], because it is too long to be laid out at once. */
@Composable
fun Modifier.groupRow(first: Boolean, last: Boolean): Modifier {
    fun shape(radius: Dp) = (if (first) radius else 0.dp).let { top -> (if (last) radius else 0.dp).let { RoundedCornerShape(top, top, it, it) } }
    return clip(shape(GROUP_RADIUS))
        .background(MaterialTheme.colorScheme.outlineVariant)
        .padding(start = 1.dp, end = 1.dp, top = if (first) 1.dp else 0.dp, bottom = 1.dp)
        .clip(shape(GROUP_RADIUS - 1.dp))
        .tile()
}

/** The surface of one row. Rows of a [Section] are such tiles with a line between them. */
@Composable
fun Modifier.tile() = background(MaterialTheme.colorScheme.surfaceContainerLow)

@Composable
fun SectionTitle(title: String, modifier: Modifier = Modifier) = Text(
    title,
    modifier.padding(start = 4.dp, bottom = 8.dp).semantics { heading() },
    style = MaterialTheme.typography.titleSmall,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)

/** A titled group of rows, each of them a [tile]. */
@Composable
fun Section(title: String? = null, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) = Column(modifier) {
    if (title != null) SectionTitle(title)
    Column(
        // The lines are what shows between the rows.
        Modifier
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.large)
            .background(MaterialTheme.colorScheme.outlineVariant)
            .padding(1.dp)
            .clip(RoundedCornerShape(GROUP_RADIUS - 1.dp)),
        verticalArrangement = Arrangement.spacedBy(1.dp),
        content = content,
    )
}

/** A row that says what it does, for settings and menus. */
@Composable
fun ActionRow(
    @DrawableRes icon: Int,
    label: String,
    modifier: Modifier = Modifier,
    text: String? = null,
    tint: Color = MaterialTheme.colorScheme.primary,
    trailing: @Composable () -> Unit = {},
) = Row(
    modifier.fillMaxWidth().tile().heightIn(min = 62.dp).padding(horizontal = 14.dp, vertical = 10.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Badge(icon, tint, 36.dp)
    Column(Modifier.weight(1f)) {
        Text(label, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium)
        if (text != null) Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    trailing()
}

/** An [ActionRow] that opens something. */
@Composable
fun LinkRow(@DrawableRes icon: Int, label: String, text: String? = null, enabled: Boolean = true, tint: Color = MaterialTheme.colorScheme.primary, onClick: () -> Unit) =
    ActionRow(icon, label, Modifier.clickable(enabled, role = Role.Button, onClick = onClick), text, tint) {
        SvmIcon(R.drawable.ic_arrow_right, modifier = Modifier.size(18.dp))
    }

/** An [ActionRow] that is on or off. The whole row takes the tap. */
@Composable
fun SwitchRow(@DrawableRes icon: Int, label: String, checked: Boolean, text: String? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) =
    ActionRow(icon, label, Modifier.toggleable(checked, enabled, Role.Switch, onValueChange = onChange), text) { Switch(checked, null, enabled = enabled) }

/** The look of every text field. */
@Composable
fun Input(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    singleLine: Boolean = true,
    minLines: Int = 1,
    error: String? = null,
    mono: Boolean = false,
    transformation: VisualTransformation = VisualTransformation.None,
    options: KeyboardOptions = KeyboardOptions.Default,
    actions: KeyboardActions = KeyboardActions.Default,
    trailing: (@Composable () -> Unit)? = null,
) {
    val interactions = remember { MutableInteractionSource() }
    val focused by interactions.collectIsFocusedAsState()
    val colors = MaterialTheme.colorScheme
    val line = when {
        error != null -> BorderStroke(if (focused) 2.dp else 1.dp, colors.error)
        focused -> focusLine()
        else -> fieldLine()
    }
    val shape = MaterialTheme.shapes.medium
    Column(modifier.fillMaxWidth()) {
        TextField(
            value,
            onChange,
            Modifier.fillMaxWidth().border(line, shape),
            label = { Text(label) },
            textStyle = MaterialTheme.typography.bodyLarge.let { if (mono) it.copy(fontFamily = Mono) else it },
            singleLine = singleLine,
            minLines = minLines,
            isError = error != null,
            visualTransformation = transformation,
            keyboardOptions = options,
            keyboardActions = actions,
            trailingIcon = trailing,
            interactionSource = interactions,
            shape = shape,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = colors.surfaceContainerLow,
                unfocusedContainerColor = colors.surfaceContainerLow,
                errorContainerColor = colors.surfaceContainerLow,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                errorIndicatorColor = Color.Transparent,
            ),
        )
        if (error != null) {
            Text(error, Modifier.padding(start = 16.dp, top = 4.dp), color = colors.error, style = MaterialTheme.typography.bodySmall)
        }
    }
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
    /** How it looks while it is shown. */
    plainly: VisualTransformation = VisualTransformation.None,
    onDone: (() -> Unit)? = null,
    action: @Composable () -> Unit = {},
) {
    var shown by remember { mutableStateOf(false) }
    val masked = !shown && !lines
    Input(
        value,
        onChange,
        label,
        modifier,
        singleLine = !lines,
        minLines = if (lines) 3 else 1,
        error = error,
        mono = !masked,
        transformation = if (masked) PasswordVisualTransformation() else plainly,
        // Tells keyboards not to learn what is typed.
        options = KeyboardOptions(
            autoCorrectEnabled = false,
            keyboardType = if (number) KeyboardType.NumberPassword else KeyboardType.Password,
            imeAction = if (lines) ImeAction.Default else if (onDone != null) ImeAction.Done else ImeAction.Next,
        ),
        actions = KeyboardActions(onDone = { onDone?.invoke() }),
        trailing = {
            Row {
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
    modifier.fillMaxWidth().heightIn(min = 54.dp),
    enabled = enabled && !busy,
    shape = MaterialTheme.shapes.medium,
) {
    if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(text)
}

/** The second choice next to a [BigButton]. */
@Composable
fun SideButton(text: String, enabled: Boolean = true, modifier: Modifier = Modifier, @DrawableRes icon: Int? = null, onClick: () -> Unit) = OutlinedButton(
    onClick,
    modifier.fillMaxWidth().heightIn(min = 54.dp),
    enabled = enabled,
    shape = MaterialTheme.shapes.medium,
    border = fieldLine(),
) {
    if (icon != null) SvmIcon(icon, modifier = Modifier.padding(end = 8.dp), tint = MaterialTheme.colorScheme.primary)
    Text(text)
}

@Composable
fun Notice(text: String, warning: Boolean = false) {
    val colors = MaterialTheme.colorScheme
    Text(
        text,
        Modifier
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.medium)
            .background(if (warning) colors.tertiaryContainer else colors.primaryContainer)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        color = if (warning) colors.onTertiaryContainer else colors.onPrimaryContainer,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** What a list shows when there is nothing in it. */
@Composable
fun Blank(@DrawableRes icon: Int, title: String, text: String? = null, modifier: Modifier = Modifier, actions: @Composable ColumnScope.() -> Unit = {}) = Column(
    modifier.fillMaxWidth().padding(32.dp),
    verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    Badge(icon, size = 80.dp)
    Text(title, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleLarge)
    if (text != null) {
        Text(
            text,
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
    actions()
}

/** The handle, under a line that sets the sheet apart from what is behind it: in the dark they have the same colour. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SheetTop() {
    val color = MaterialTheme.colorScheme.outline.copy(alpha = 0.6f)
    Box(
        Modifier.fillMaxWidth().drawBehind {
            val width = 1.dp.toPx()
            drawRoundRect(
                Brush.verticalGradient(listOf(color, Color.Transparent), endY = size.height),
                Offset(width / 2, width / 2),
                Size(size.width - width, size.height * 2),
                CornerRadius(20.dp.toPx() - width / 2),
                style = Stroke(width),
            )
        },
        contentAlignment = Alignment.Center,
    ) { BottomSheetDefaults.DragHandle() }
}

/** A panel from the bottom edge. [footer] stays in view while [content] scrolls. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(title: String, onDismiss: () -> Unit, footer: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) = ModalBottomSheet(
    onDismiss,
    sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    containerColor = MaterialTheme.colorScheme.background,
    dragHandle = { SheetTop() },
) {
    Column(Modifier.padding(horizontal = 16.dp).navigationBarsPadding()) {
        Text(title, Modifier.padding(start = 4.dp, bottom = 16.dp).semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        Column(
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            content = content,
        )
        if (footer != null) Box(Modifier.padding(bottom = 16.dp)) { footer() }
    }
}

/** One of several answers, with a tick on the chosen one. */
@Composable
fun ChoiceRow(label: String, chosen: Boolean, modifier: Modifier = Modifier, @DrawableRes icon: Int? = null, count: Int? = null, onChoose: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier
            .fillMaxWidth()
            .background(if (chosen) colors.primaryContainer else colors.surfaceContainerLow)
            .selectable(chosen, role = Role.RadioButton, onClick = onChoose)
            .heightIn(min = 54.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val ink = if (chosen) colors.onPrimaryContainer else colors.onSurface
        if (icon != null) SvmIcon(icon, tint = if (chosen) ink else colors.onSurfaceVariant)
        Text(label, Modifier.weight(1f), color = ink, fontWeight = if (chosen) FontWeight.SemiBold else null)
        if (count != null) Text("$count", color = if (chosen) ink else colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        if (chosen) SvmIcon(R.drawable.ic_check, modifier = Modifier.size(20.dp), tint = ink)
    }
}

/** A row next to [ChoiceRow]s that adds one more to them. */
@Composable
fun AddRow(label: String, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().tile().clickable(role = Role.Button, onClick = onClick).heightIn(min = 54.dp).padding(horizontal = 16.dp, vertical = 10.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    SvmIcon(R.drawable.ic_plus, tint = MaterialTheme.colorScheme.primary)
    Text(label, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Medium)
}

/** Looks like a filled-in [Input], but its value is chosen. */
@Composable
fun ChoiceField(label: String, value: String, onClick: () -> Unit) = Row(
    Modifier
        .fillMaxWidth()
        .clip(MaterialTheme.shapes.medium)
        .tile()
        .border(fieldLine(), MaterialTheme.shapes.medium)
        .clickable(onClickLabel = stringResource(R.string.choose), role = Role.Button, onClick = onClick)
        .heightIn(min = 56.dp)
        .padding(start = 16.dp, end = 13.dp, top = 8.dp, bottom = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
    }
    SvmIcon(R.drawable.ic_chevron)
}

/** Asks for one of [options]. */
@Composable
fun <T> ChoiceSheet(title: String, options: List<T>, chosen: T?, name: @Composable (T) -> String, onChoose: (T) -> Unit, onDismiss: () -> Unit) =
    Sheet(title, onDismiss) {
        Section {
            for (option in options) {
                ChoiceRow(name(option), option == chosen) {
                    onDismiss()
                    onChoose(option)
                }
            }
        }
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

/** Asks for a password, twice when it is a new one. Stays open and says so while it is [busy] or when there is a [problem]. */
@Composable
fun PasswordDialog(
    title: String,
    text: String,
    isNew: Boolean = false,
    label: String = stringResource(R.string.password),
    problem: String? = null,
    busy: Boolean = false,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    var password by remember { mutableStateOf("") }
    var repeated by remember { mutableStateOf("") }
    // Said of what was typed before.
    var changed by remember(problem, busy) { mutableStateOf(false) }
    val ready = password.isNotEmpty() && (!isNew || password == repeated)
    FormDialog(title, stringResource(R.string.continue_), ready, busy, { onConfirm(password) }, onDismiss) {
        Text(text)
        SecretInput(
            password,
            { password = it; changed = true },
            label,
            error = problem.takeUnless { changed },
            onDone = if (isNew) null else ({ if (ready && !busy) onConfirm(password) }),
        )
        if (isNew) {
            if (password.isNotEmpty()) Strength(password)
            SecretInput(repeated, { repeated = it }, stringResource(R.string.repeat_password), error = mismatch(password, repeated))
        }
    }
}

/** A dialog with something to fill in. */
@Composable
fun FormDialog(
    title: String,
    confirm: String,
    ready: Boolean,
    busy: Boolean,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    danger: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) = AlertDialog(
    onDismissRequest = { if (!busy) onDismiss() },
    // A tap next to it would lose what was typed.
    properties = DialogProperties(dismissOnClickOutside = false),
    title = { Text(title) },
    text = { Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp), content = content) },
    confirmButton = {
        TextButton(onConfirm, enabled = ready && !busy) {
            if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else Text(confirm, color = if (danger && ready) MaterialTheme.colorScheme.error else Color.Unspecified)
        }
    },
    dismissButton = { TextButton(onDismiss, enabled = !busy) { Text(stringResource(R.string.cancel)) } },
)

@Composable
fun mismatch(password: String, repeated: String): String? =
    if (repeated.isNotEmpty() && !password.startsWith(repeated)) stringResource(R.string.passwords_differ) else null
