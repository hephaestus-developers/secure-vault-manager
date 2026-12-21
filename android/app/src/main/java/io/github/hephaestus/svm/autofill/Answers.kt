package io.github.hephaestus.svm.autofill

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.service.autofill.Dataset
import android.service.autofill.FillResponse
import android.service.autofill.SaveInfo
import android.view.autofill.AutofillId
import android.view.autofill.AutofillValue
import android.widget.RemoteViews
import io.github.hephaestus.svm.ItemDocument
import io.github.hephaestus.svm.R
import uniffi.svm_mobile.ItemSummary
import uniffi.svm_mobile.Vault

/** Builds what the autofill service gives to Android. */
class Answers(private val context: Context) {
    /** The logins for the page, and a way to pick any other one. */
    fun logins(vault: Vault, screen: ScreenLogin): FillResponse {
        val response = FillResponse.Builder()
        for (item in screen.page?.let(vault::loginsFor).orEmpty().take(MAX_LOGINS)) {
            response.addDataset(login(vault, item, screen))
        }
        response.addDataset(
            empty(screen, row(context.getString(R.string.autofill_pick), context.getString(R.string.app_name)))
                .setAuthentication(sender(AutofillActivity.PICK, screen))
                .build(),
        )
        return response.saving(screen).build()
    }

    /** Before the vault is open: one row that asks to unlock. */
    fun locked(screen: ScreenLogin): FillResponse = FillResponse.Builder()
        .setAuthentication(
            screen.ids.toTypedArray(),
            sender(AutofillActivity.UNLOCK, screen),
            row(context.getString(R.string.autofill_unlock), context.getString(R.string.app_name)),
        )
        .saving(screen)
        .build()

    fun login(vault: Vault, item: ItemSummary, screen: ScreenLogin): Dataset {
        val document = ItemDocument(vault.itemJson(item.id))
        val row = row(item.title, item.username)
        val dataset = Dataset.Builder(row)
        screen.form.username?.let { dataset.setValue(it.id, AutofillValue.forText(document["username"]), row) }
        screen.form.password?.let { dataset.setValue(it.id, AutofillValue.forText(document["password"]), row) }
        return dataset.build()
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
