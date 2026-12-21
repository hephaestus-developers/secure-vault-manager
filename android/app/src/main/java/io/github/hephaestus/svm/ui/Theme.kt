package io.github.hephaestus.svm.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// The colours of the desktop app, see `crates/svm-desktop/src/theme.rs`.
private val Light = lightColorScheme(
    primary = Color(0xFF0D7480),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFE3F1F2),
    onPrimaryContainer = Color(0xFF08525A),
    secondary = Color(0xFF526070),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFD5E8EA),
    onSecondaryContainer = Color(0xFF17212B),
    tertiary = Color(0xFF8F5400),
    onTertiary = Color.White,
    tertiaryContainer = Color(0xFFFDF4E3),
    onTertiaryContainer = Color(0xFF8F5400),
    background = Color(0xFFEEF1F4),
    onBackground = Color(0xFF17212B),
    surface = Color(0xFFEEF1F4),
    onSurface = Color(0xFF17212B),
    onSurfaceVariant = Color(0xFF526070),
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color.White,
    surfaceContainer = Color.White,
    surfaceContainerHigh = Color.White,
    surfaceContainerHighest = Color(0xFFF5F7F9),
    outline = Color(0xFF7A8896),
    outlineVariant = Color(0xFFE1E6EB),
    error = Color(0xFFB42335),
    onError = Color.White,
    errorContainer = Color(0xFFFDEEEE),
    onErrorContainer = Color(0xFFB42335),
    inverseSurface = Color(0xFF17212B),
    inverseOnSurface = Color(0xFFE4EAF0),
)

private val Dark = darkColorScheme(
    primary = Color(0xFF5EC4CC),
    onPrimary = Color(0xFF06181A),
    primaryContainer = Color(0xFF1F3A41),
    onPrimaryContainer = Color(0xFF82D6DC),
    secondary = Color(0xFF97A5B3),
    onSecondary = Color(0xFF0F1419),
    secondaryContainer = Color(0xFF27424A),
    onSecondaryContainer = Color(0xFFE4EAF0),
    tertiary = Color(0xFFF0B35A),
    onTertiary = Color(0xFF241800),
    tertiaryContainer = Color(0xFF33302A),
    onTertiaryContainer = Color(0xFFF0B35A),
    background = Color(0xFF10151B),
    onBackground = Color(0xFFE4EAF0),
    surface = Color(0xFF10151B),
    onSurface = Color(0xFFE4EAF0),
    onSurfaceVariant = Color(0xFF97A5B3),
    surfaceContainerLowest = Color(0xFF131A21),
    surfaceContainerLow = Color(0xFF1B232C),
    surfaceContainer = Color(0xFF1B232C),
    surfaceContainerHigh = Color(0xFF232D38),
    surfaceContainerHighest = Color(0xFF232D38),
    outline = Color(0xFF6B7B8B),
    outlineVariant = Color(0xFF29333E),
    error = Color(0xFFFF8A8F),
    onError = Color(0xFF2A0608),
    errorContainer = Color(0xFF382A32),
    onErrorContainer = Color(0xFFFF8A8F),
    inverseSurface = Color(0xFFE4EAF0),
    inverseOnSurface = Color(0xFF17212B),
)

private val LightCategories = listOf(0xFF1F5FA8, 0xFF0B6B75, 0xFF6A4BB5, 0xFF9A3B8F, 0xFF8F5400, 0xFFB2453A).map(::Color)
private val DarkCategories = listOf(0xFF7FB4EE, 0xFF5EC4CC, 0xFFB3A0F0, 0xFFE09AD6, 0xFFF0B35A, 0xFFF29A8C).map(::Color)

@Composable
fun categoryColor(index: Int): Color = (if (isSystemInDarkTheme()) DarkCategories else LightCategories)[index]

@Composable
fun SvmTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Dark else Light, content = content)
}
