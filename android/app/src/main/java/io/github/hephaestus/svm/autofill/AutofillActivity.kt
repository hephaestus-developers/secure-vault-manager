package io.github.hephaestus.svm.autofill

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Parcelable
import android.view.autofill.AutofillManager
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.ItemType
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.protect
import io.github.hephaestus.svm.speak
import io.github.hephaestus.svm.ui.AppModel
import io.github.hephaestus.svm.ui.BehindDoor
import io.github.hephaestus.svm.ui.BigButton
import io.github.hephaestus.svm.ui.Blank
import io.github.hephaestus.svm.ui.ConfirmDialog
import io.github.hephaestus.svm.ui.Input
import io.github.hephaestus.svm.ui.ItemList
import io.github.hephaestus.svm.ui.Messages
import io.github.hephaestus.svm.ui.Notice
import io.github.hephaestus.svm.ui.Phase
import io.github.hephaestus.svm.ui.SearchField
import io.github.hephaestus.svm.ui.SecretInput
import io.github.hephaestus.svm.ui.SvmTheme
import io.github.hephaestus.svm.ui.TopBar
import io.github.hephaestus.svm.ui.inside
import kotlinx.coroutines.launch
import uniffi.svm_mobile.ItemSummary
import uniffi.svm_mobile.Vault

/** What autofill needs the user for: unlocking, picking a login, or saving a new one. */
class AutofillActivity : FragmentActivity() {
    private val model: AppModel by viewModels()

    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        speak()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val screen = intent.getScreen()
        if (screen == null) {
            finish()
            return
        }
        enableEdgeToEdge()
        protect(model.settings)
        setContent {
            SvmTheme {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    when {
                        model.phase == Phase.Open && intent.action == UNLOCK ->
                            LaunchedEffect(Unit) { answer { Answers(this@AutofillActivity, keyboard()).logins(it, screen) } }
                        model.phase == Phase.Open || model.phase == Phase.Locked ->
                            BehindDoor(model, this, stringResource(R.string.autofill_unlock_text, name(screen))) {
                                if (intent.action == PICK) PickLogin(screen) else SaveLogin(screen)
                            }
                    }
                    // At the top, clear of the keyboard and what is being typed.
                    Box(Modifier.fillMaxSize()) { Messages(model, Modifier.align(Alignment.TopCenter).statusBarsPadding()) }
                }
            }
        }
    }

    /** The keyboard waits for rows of its own after unlocking, too. */
    @Suppress("DEPRECATION")
    private fun keyboard(): KeyboardRows? =
        if (Build.VERSION.SDK_INT < 30) null
        else KeyboardRows.of(this, intent.getParcelableExtra(AutofillManager.EXTRA_INLINE_SUGGESTIONS_REQUEST))

    /** What the user knows the page or app by. */
    private fun name(screen: ScreenLogin): String = screen.site?.removePrefix("https://") ?: try {
        packageManager.getApplicationLabel(packageManager.getApplicationInfo(screen.app, 0)).toString()
    } catch (_: PackageManager.NameNotFoundException) {
        screen.app
    }

    /** Hands the result to Android, which fills it in. */
    private fun answer(build: (Vault) -> Parcelable) {
        lifecycleScope.launch {
            val result = model.read(build)
            if (result != null) setResult(RESULT_OK, Intent().putExtra(AutofillManager.EXTRA_AUTHENTICATION_RESULT, result))
            // Otherwise the reason is on the screen; there is none to see when it was only about unlocking.
            if (result != null || intent.action == UNLOCK) finish()
        }
    }

    @Composable
    private fun PickLogin(screen: ScreenLogin) {
        var query by remember { mutableStateOf("") }
        var chosen by remember { mutableStateOf<ItemSummary?>(null) }
        Scaffold(topBar = { TopBar(stringResource(R.string.autofill_pick).removeSuffix("…"), ::finish) }) { space ->
            Column(Modifier.inside(space)) {
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Notice(stringResource(R.string.autofill_pick_text, name(screen)), warning = true)
                    SearchField(query, { query = it })
                }
                val logins = model.items.filter { it.category == ItemType.Login.id && !it.trashed && !it.archived && AppModel.matches(it, query) }
                when {
                    logins.isNotEmpty() -> ItemList(logins, byName = query.isBlank(), bottom = 24.dp) { chosen = it }
                    query.isBlank() -> Blank(R.drawable.ic_login, stringResource(R.string.no_logins), stringResource(R.string.no_logins_text))
                    else -> Blank(R.drawable.ic_search, stringResource(R.string.nothing_found), stringResource(R.string.try_another_word))
                }
            }
        }
        chosen?.let { item ->
            ConfirmDialog(
                stringResource(R.string.autofill_confirm, item.title),
                stringResource(R.string.autofill_confirm_text, name(screen)),
                stringResource(R.string.autofill_fill),
                onConfirm = { answer { Answers(this).login(it, item, screen) } },
                onDismiss = { chosen = null },
            )
        }
    }

    @Composable
    private fun SaveLogin(screen: ScreenLogin) {
        val typed = remember { toSave }
        if (typed == null) {
            LaunchedEffect(Unit) { finish() }
            return
        }
        var known by remember { mutableStateOf<ItemSummary?>(null) }
        LaunchedEffect(Unit) {
            val page = screen.page ?: return@LaunchedEffect
            known = model.read { vault -> vault.loginsFor(page).firstOrNull { it.username == typed.username } }
        }
        var title by remember { mutableStateOf(name(screen).substringAfter("://").removePrefix("www.")) }
        var username by remember { mutableStateOf(typed.username) }
        var password by remember { mutableStateOf(typed.password) }
        val existing = known
        Scaffold(topBar = { TopBar(stringResource(if (existing == null) R.string.save_login else R.string.update_login), ::finish) }) { space ->
            Column(
                Modifier.inside(space).verticalScroll(rememberScrollState()).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (existing == null) {
                    Input(title, { title = it }, stringResource(R.string.title))
                    Input(username, { username = it }, stringResource(R.string.username))
                } else {
                    Text(stringResource(R.string.update_login_text, existing.title))
                }
                SecretInput(password, { password = it }, stringResource(R.string.password))
                BigButton(stringResource(R.string.save), password.isNotEmpty() && title.isNotBlank(), model.busy) {
                    lifecycleScope.launch {
                        val saved = model.read { vault ->
                            val item = if (existing != null) ItemDocument(vault.itemJson(existing.id)) else {
                                ItemDocument.new(ItemType.Login, "").also {
                                    it["title"] = title.trim()
                                    it["username"] = username.trim()
                                    it["websiteUrl"] = screen.site.orEmpty()
                                }
                            }
                            item["password"] = password
                            vault.saveItemJson(item.toString())
                        }
                        if (saved != null) finish()
                    }
                }
            }
        }
    }

    override fun onDestroy() {
        if (isFinishing) toSave = null
        super.onDestroy()
    }

    companion object {
        const val UNLOCK = "io.github.hephaestus.svm.UNLOCK"
        const val PICK = "io.github.hephaestus.svm.PICK"
        const val SAVE = "io.github.hephaestus.svm.SAVE"

        @Volatile
        var toSave: NewLogin? = null

        fun sender(context: Context, action: String, screen: ScreenLogin): IntentSender {
            val intent = Intent(context, AutofillActivity::class.java).setAction(action).putScreen(screen)
            return PendingIntent.getActivity(context, action.hashCode(), intent, MUTABLE).intentSender
        }
    }
}
