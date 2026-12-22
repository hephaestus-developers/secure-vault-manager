package io.github.hephaestus.svm

import android.content.Context
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.fragment.app.FragmentActivity
import io.github.hephaestus.svm.ui.AppModel
import io.github.hephaestus.svm.ui.SvmApp
import io.github.hephaestus.svm.ui.SvmTheme

class MainActivity : FragmentActivity() {
    private val model: AppModel by viewModels()

    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        speak()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        protect(model.settings)
        setContent { SvmTheme { SvmApp(model, this) } }
    }

    override fun onStart() {
        super.onStart()
        model.onShown()
    }
}

/** Keeps the window out of screenshots, the app switcher and other autofill services. */
fun FragmentActivity.protect(settings: Settings) {
    val secure = WindowManager.LayoutParams.FLAG_SECURE
    if (settings.allowScreenshots) window.clearFlags(secure) else window.addFlags(secure)
    window.decorView.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
}
