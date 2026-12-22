package io.github.hephaestus.svm

import android.content.Context
import androidx.core.content.edit

/** Choices of this phone. Nothing here is secret or synced. */
class Settings(context: Context) {
    private val prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var lockAfterMinutes: Int
        get() = prefs.getInt("lock_after_minutes", 1)
        set(value) = prefs.edit { putInt("lock_after_minutes", value) }

    /** `0` leaves the clipboard alone. */
    var clearClipboardSeconds: Int
        get() = prefs.getInt("clear_clipboard_seconds", 45)
        set(value) = prefs.edit { putInt("clear_clipboard_seconds", value) }

    /** A language tag, or empty for that of the phone. Only used before Android 13, see [Language]. */
    var language: String
        get() = prefs.getString("language", null).orEmpty()
        set(value) = prefs.edit { putString("language", value) }

    var allowScreenshots: Boolean
        get() = prefs.getBoolean("allow_screenshots", false)
        set(value) = prefs.edit { putBoolean("allow_screenshots", value) }
}
