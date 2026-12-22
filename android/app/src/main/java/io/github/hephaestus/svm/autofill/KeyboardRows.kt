package io.github.hephaestus.svm.autofill

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.BlendMode
import android.graphics.drawable.Icon
import android.service.autofill.InlinePresentation
import android.view.inputmethod.InlineSuggestionsRequest
import android.widget.inline.InlinePresentationSpec
import androidx.annotation.DrawableRes
import androidx.annotation.RequiresApi
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.v1.InlineSuggestionUi
import io.github.hephaestus.svm.MainActivity
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.ItemSummary

/**
 * The suggestions in the bar above the keyboard, from Android 11 on. Android draws them: the
 * keyboard itself does not get to know what they say.
 */
@RequiresApi(30)
class KeyboardRows private constructor(private val context: Context, private val specs: List<InlinePresentationSpec>, count: Int) {
    /** How many logins there is room for next to the way to all others. */
    val logins = (count - 1).coerceIn(0, MAX_LOGINS)
    private var used = 0

    fun login(item: ItemSummary): InlinePresentation? =
        row(item.title.ifBlank { context.getString(R.string.untitled) }, item.username, R.drawable.app_logo, ownColours = true)

    fun pick(): InlinePresentation? = row(context.getString(R.string.autofill_other), "", R.drawable.ic_search)

    fun unlock(): InlinePresentation? = row(context.getString(R.string.autofill_unlock), "", R.drawable.ic_lock)

    // The slice is how the library hands over its content.
    @SuppressLint("RestrictedApi")
    private fun row(title: String, text: String, @DrawableRes icon: Int, ownColours: Boolean = false): InlinePresentation? {
        // The last one stands for all that follow.
        val spec = specs.getOrNull(used.coerceAtMost(specs.lastIndex)) ?: return null
        used++
        // What a long press leads to.
        val app = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val image = Icon.createWithResource(context, icon)
        if (ownColours) image.setTintBlendMode(BlendMode.DST)
        val content = InlineSuggestionUi.newContentBuilder(app)
            .setTitle(title)
            .setStartIcon(image)
            .setContentDescription(if (text.isEmpty()) title else "$title, $text")
        if (text.isNotEmpty()) content.setSubtitle(text)
        return InlinePresentation(content.build().slice, spec, false)
    }

    companion object {
        private const val MAX_LOGINS = 8

        /** `null` when the keyboard shows no suggestions, or none in a form known here. */
        fun of(context: Context, request: InlineSuggestionsRequest?): KeyboardRows? {
            val specs = request?.inlinePresentationSpecs.orEmpty()
            val isKnown = specs.isNotEmpty() && specs.all { UiVersions.INLINE_UI_VERSION_1 in UiVersions.getVersions(it.style) }
            return if (request != null && isKnown) KeyboardRows(context, specs, request.maxSuggestionCount) else null
        }
    }
}
