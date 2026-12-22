package io.github.hephaestus.svm.autofill

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.os.Build
import android.service.autofill.Dataset
import android.service.autofill.FillResponse
import android.service.autofill.InlinePresentation
import android.service.autofill.SaveInfo
import android.view.autofill.AutofillId
import android.view.autofill.AutofillValue
import android.widget.RemoteViews
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.ItemSummary
import uniffi.svm_mobile.Vault

/** Builds what the autofill service gives to Android. */
class Answers(private val context: Context, private val keyboard: KeyboardRows? = null) {
    /** The logins for the page, and a way to pick any other one. */
    fun logins(vault: Vault, screen: ScreenLogin): FillResponse {
        val response = FillResponse.Builder()
        for (item in screen.page?.let(vault::loginsFor).orEmpty().take(keyboard?.logins ?: MAX_LOGINS)) {
            response.addDataset(login(vault, item, screen))
        }
        response.addDataset(
            empty(screen, row(context.getString(R.string.autofill_pick), context.getString(R.string.app_name)))
                .onKeyboard(keyboard?.pick())
                .setAuthentication(sender(AutofillActivity.PICK, screen))
                .build(),
        )
        return response.saving(screen).build()
    }

    /** Before the vault is open: one row that asks to unlock. */
    @Suppress("DEPRECATION")
    fun locked(screen: ScreenLogin): FillResponse {
        val ids = screen.ids.toTypedArray()
        val sender = sender(AutofillActivity.UNLOCK, screen)
        val row = row(context.getString(R.string.autofill_unlock), context.getString(R.string.app_name))
        val onKeyboard = keyboard?.unlock()
        val response = FillResponse.Builder()
        if (Build.VERSION.SDK_INT >= 30 && onKeyboard != null) {
            response.setAuthentication(ids, sender, row, onKeyboard)
        } else {
            response.setAuthentication(ids, sender, row)
        }
        return response.saving(screen).build()
    }

    fun login(vault: Vault, item: ItemSummary, screen: ScreenLogin): Dataset {
        val document = ItemDocument(vault.itemJson(item.id))
        val row = row(item.title.ifBlank { context.getString(R.string.untitled) }, item.username)
        val dataset = Dataset.Builder(row).onKeyboard(keyboard?.login(item))
        screen.form.username?.let { dataset.setValue(it.id, AutofillValue.forText(document["username"]), row) }
        screen.form.password?.let { dataset.setValue(it.id, AutofillValue.forText(document["password"]), row) }
        return dataset.build()
    }

    @Suppress("DEPRECATION")
    private fun Dataset.Builder.onKeyboard(row: InlinePresentation?) = apply {
        if (Build.VERSION.SDK_INT >= 30 && row != null) setInlinePresentation(row)
    }

    private fun empty(screen: ScreenLogin, row: RemoteViews) = Dataset.Builder(row).apply {
        for (id in screen.ids) setValue(id, null, row)
    }

    private fun FillResponse.Builder.saving(screen: ScreenLogin) = apply {
        val password = screen.form.password ?: return@apply
        val save = SaveInfo.Builder(SaveInfo.SAVE_DATA_TYPE_USERNAME or SaveInfo.SAVE_DATA_TYPE_PASSWORD, arrayOf(password.id))
        screen.form.username?.let { save.setOptionalIds(arrayOf(it.id)) }
        setSaveInfo(save.build())
    }

    private fun row(title: String, text: String) = RemoteViews(context.packageName, R.layout.autofill_row).apply {
        setTextViewText(R.id.title, title)
        setTextViewText(R.id.text, text)
    }

    private fun sender(action: String, screen: ScreenLogin): IntentSender = AutofillActivity.sender(context, action, screen)

    private companion object {
        const val MAX_LOGINS = 8
    }
}

/** The fields to fill, for a trip through an [Intent]. */
fun Intent.putScreen(screen: ScreenLogin): Intent = this
    .putExtra("app", screen.app)
    .putExtra("origin", screen.form.origin)
    .putExtra("username", screen.form.username?.id)
    .putExtra("password", screen.form.password?.id)

@Suppress("DEPRECATION")
fun Intent.getScreen(): ScreenLogin? {
    val origin = getStringExtra("origin")
    val field = { name: String -> getParcelableExtra<AutofillId>(name)?.let { FormField(it, origin) } }
    return ScreenLogin(getStringExtra("app") ?: return null, LoginForm(origin, field("username"), field("password")))
}

/** Android adds the page to the intent, so it must be able to change it. */
val MUTABLE = PendingIntent.FLAG_CANCEL_CURRENT or if (android.os.Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
