package io.github.hephaestus.svm.autofill

import android.app.assist.AssistStructure
import android.app.assist.AssistStructure.ViewNode
import android.os.Build
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId

/**
 * Browsers whose word about the page they show is taken. Any app can claim to show
 * `https://bank.example`; for the others the user picks the login.
 */
private val BROWSERS = setOf(
    "com.android.chrome", "com.chrome.beta", "com.chrome.dev", "com.chrome.canary", "org.chromium.chrome",
    "org.mozilla.firefox", "org.mozilla.firefox_beta", "org.mozilla.fenix", "org.mozilla.focus",
    "org.mozilla.fennec_fdroid", "com.brave.browser", "com.brave.browser_beta",
    "com.microsoft.emmx", "com.opera.browser", "com.opera.mini.native", "com.sec.android.app.sbrowser",
    "com.vivaldi.browser", "com.duckduckgo.mobile.android", "org.cromite.cromite",
    "app.vanadium.browser", "us.spotco.fennec_dos", "org.torproject.torbrowser", "com.coccoc.trinhduyet",
)

/** The login form on the screen, and the app it belongs to. */
class ScreenLogin(val app: String, val form: LoginForm<AutofillId>) {
    /** The website it is on, when a browser says so. */
    val site: String?
        get() = form.origin?.takeIf { app in BROWSERS }

    /** The page to look logins up for: anyone on the network can fake one without HTTPS. */
    val page: String?
        get() = site?.takeIf { it.startsWith("https://") }

    val ids: List<AutofillId>
        get() = listOfNotNull(form.username?.id, form.password?.id)
}

fun readScreen(structure: AssistStructure): ScreenLogin? {
    val fields = mutableListOf<FormField<AutofillId>>()
    for (index in 0 until structure.windowNodeCount) {
        collect(structure.getWindowNodeAt(index).rootViewNode, null, fields)
    }
    val form = findLogin(fields) ?: return null
    return ScreenLogin(structure.activityComponent.packageName, form)
}

private fun collect(node: ViewNode, around: String?, fields: MutableList<FormField<AutofillId>>) {
    val domain = node.webDomain?.takeIf(String::isNotEmpty)
    val origin = if (domain == null) around else "${schemeOf(node)}://$domain"
    val id = node.autofillId
    if (id != null && node.visibility == View.VISIBLE && node.isEnabled && isInput(node)) {
        val variation = node.inputType and InputType.TYPE_MASK_VARIATION
        val isText = node.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT || node.inputType == 0
        fields += FormField(
            id = id,
            origin = origin,
            hints = node.autofillHints?.toList().orEmpty(),
            html = node.htmlInfo?.attributes?.associate { it.first.lowercase() to it.second.orEmpty() }.orEmpty(),
            name = node.idEntry.orEmpty(),
            isPassword = isText && variation in PASSWORDS ||
                node.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD,
            isEmail = isText && variation in EMAILS,
            isText = isText,
            isFocused = node.isFocused,
            value = node.autofillValue?.takeIf { it.isText }?.textValue?.toString().orEmpty(),
        )
    }
    for (index in 0 until node.childCount) collect(node.getChildAt(index), origin, fields)
}

private fun schemeOf(node: ViewNode): String =
    // Before Android 9 the scheme is not told; nearly every login page uses HTTPS.
    if (Build.VERSION.SDK_INT >= 28) node.webScheme ?: "https" else "https"

private fun isInput(node: ViewNode) =
    node.autofillType == View.AUTOFILL_TYPE_TEXT && (node.htmlInfo == null || node.htmlInfo?.tag.equals("input", ignoreCase = true))

private val PASSWORDS = setOf(
    InputType.TYPE_TEXT_VARIATION_PASSWORD,
    InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
    InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
)
private val EMAILS = setOf(InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS)
