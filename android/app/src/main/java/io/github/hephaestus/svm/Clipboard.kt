package io.github.hephaestus.svm

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle

/** Copies values; secret ones are hidden from previews and cleared again. */
class Clipboard(context: Context, private val settings: Settings) {
    private val manager = context.getSystemService(ClipboardManager::class.java)
    private val clear = Runnable {
        if (Build.VERSION.SDK_INT >= 28) manager.clearPrimaryClip() else manager.setPrimaryClip(ClipData.newPlainText("", ""))
    }

    fun copy(text: String, secret: Boolean) {
        val clip = ClipData.newPlainText("", text)
        timer.removeCallbacksAndMessages(null)
        if (secret) {
            val name = if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE"
            clip.description.extras = PersistableBundle().apply { putBoolean(name, true) }
            val seconds = settings.clearClipboardSeconds
            if (seconds > 0) timer.postDelayed(clear, seconds * 1000L)
        }
        manager.setPrimaryClip(clip)
    }

    private companion object {
        /** Shared, so that a later copy anywhere in the app cancels an earlier clearing. */
        val timer = Handler(Looper.getMainLooper())
    }
}
