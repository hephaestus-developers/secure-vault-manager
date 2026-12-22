package io.github.hephaestus.svm

import android.content.Context
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assume.assumeFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The way through the app a new user takes. Needs a phone where the app has no vault. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class AppTest {
    @get:Rule
    val compose = createEmptyComposeRule()
    private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext

    private fun text(id: Int) = context.getString(id)
    private fun await(text: String) = compose.waitUntilAtLeastOneExists(hasText(text), 30_000)
    private fun tap(id: Int) = compose.onNodeWithText(text(id)).performClick()
    private fun tapIcon(id: Int) = compose.onNodeWithContentDescription(text(id)).performClick()
    private fun type(label: Int, value: String) =
        compose.onNode(hasSetTextAction() and hasText(text(label))).performScrollTo().performTextInput(value)

    @Test
    fun setUpAddLockAndUnlock() {
        assumeFalse("This phone has a vault", context.filesDir.resolve("vault/vault.svm").exists())
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            await(text(R.string.setup_title))
            type(R.string.master_password, "correct horse battery")
            type(R.string.repeat_password, "correct horse battery")
            compose.onNodeWithText(text(R.string.create_vault)).performScrollTo().performClick()
            await(text(R.string.recovery_key))
            // The key is shown until it is saved, even when the vault locks itself in between.
            (context.applicationContext as App).session.lock()
            await(text(R.string.unlock_title))
            type(R.string.master_password, "correct horse battery")
            tap(R.string.unlock)
            await(text(R.string.recovery_key_saved))
            compose.onNode(isToggleable()).performScrollTo().performClick()
            compose.onNodeWithText(text(R.string.continue_)).performScrollTo().performClick()
            await(text(R.string.empty_vault))

            tapIcon(R.string.add_item)
            await(text(R.string.type_login))
            tap(R.string.type_login)
            await(text(R.string.title))
            type(R.string.title, "GitHub")
            type(R.string.username, "octocat")
            type(R.string.password, "s3cret")
            // What is not saved yet outlives the activity.
            scenario.recreate()
            await("octocat")
            tap(R.string.save)
            await("octocat")

            compose.onNodeWithText("GitHub").performClick()
            await(text(R.string.password))
            tapIcon(R.string.show)
            await("s3cret")
            scenario.recreate()
            await("octocat")
            tapIcon(R.string.back)
            await(text(R.string.search))

            tapIcon(R.string.lock)
            await(text(R.string.unlock_title))
            type(R.string.master_password, "wrong")
            tap(R.string.unlock)
            await(text(R.string.error_wrong_password))
            compose.onNode(hasSetTextAction() and hasText(text(R.string.master_password))).performTextReplacement("correct horse battery")
            tap(R.string.unlock)
            await("octocat")
        }
    }
}
