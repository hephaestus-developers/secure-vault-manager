package io.github.hephaestus.svm.autofill

import android.content.Context
import android.content.Intent
import android.net.Uri

/**
 * Chrome fills in from its own password manager until the user lets other services in, in its
 * settings. Being chosen in the settings of Android is not enough there.
 */
object Chrome {
    private const val APP = "com.android.chrome"
    private val STATE = Uri.parse("content://$APP.AutofillThirdPartyModeContentProvider/autofill_third_party_mode")

    /** Whether Chrome is here and says that it keeps other services out. */
    fun keepsOthersOut(context: Context): Boolean = try {
        context.contentResolver.query(STATE, arrayOf("autofill_third_party_state"), null, null, null)
            ?.use { it.moveToFirst() && it.getInt(0) == 0 } == true
    } catch (_: RuntimeException) {
        // Another app's code: whatever it throws, there is nothing to tell the user.
        false
    }

    /** Opens the settings of Chrome where this is changed. */
    fun settings(): Intent = Intent(Intent.ACTION_APPLICATION_PREFERENCES)
        .addCategory(Intent.CATEGORY_DEFAULT)
        .addCategory(Intent.CATEGORY_APP_BROWSER)
        .addCategory(Intent.CATEGORY_PREFERENCE)
        .setPackage(APP)
}
