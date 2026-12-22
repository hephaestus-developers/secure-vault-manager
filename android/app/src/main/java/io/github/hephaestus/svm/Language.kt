package io.github.hephaestus.svm

import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList
import androidx.annotation.RequiresApi
import androidx.fragment.app.FragmentActivity
import java.util.Locale

/**
 * What the app is written in. Android 13 and later keep the choice, shared with the settings of
 * the phone; before that it is kept and applied here.
 */
enum class Language(val tag: String) {
    /** As the phone. */
    System(""),
    English("en"),
    Vietnamese("vi");

    companion object {
        fun of(context: Context): Language {
            val tag = if (Build.VERSION.SDK_INT >= 33) manager(context).applicationLocales.get(0)?.language else Settings(context).language
            return entries.firstOrNull { it.tag == tag.orEmpty() } ?: System
        }

        fun choose(activity: FragmentActivity, language: Language) {
            if (language == of(activity)) return
            if (Build.VERSION.SDK_INT >= 33) {
                manager(activity).applicationLocales = LocaleList.forLanguageTags(language.tag)
            } else {
                Settings(activity).language = language.tag
                activity.recreate()
            }
        }

        @RequiresApi(33)
        private fun manager(context: Context) = context.getSystemService(LocaleManager::class.java)
    }
}

/** The chosen language where Android does not see to it, or `null`. */
private fun ownLocale(context: Context): Locale? =
    if (Build.VERSION.SDK_INT >= 33) null else Language.of(context).tag.takeIf(String::isNotEmpty)?.let(Locale::forLanguageTag)

// Only the language is set: everything else still follows the phone.
private fun only(locale: Locale) = Configuration().apply {
    fontScale = 0f
    setLocale(locale)
}

/** This context with its texts in the chosen language, for what is not on a screen. */
fun Context.speaking(): Context = ownLocale(this)?.let { createConfigurationContext(only(it)) } ?: this

/** Puts the screen in the chosen language. To be called when its base context is there. */
fun FragmentActivity.speak() {
    if (Build.VERSION.SDK_INT >= 33) return
    val locale = ownLocale(this)
    if (locale != null) applyOverrideConfiguration(only(locale))
    // For what does not ask a context, such as the order of names.
    Locale.setDefault(locale ?: Resources.getSystem().configuration.locales.get(0))
}
