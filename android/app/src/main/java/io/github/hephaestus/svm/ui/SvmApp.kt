package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import io.github.hephaestus.svm.R
import kotlinx.coroutines.flow.collectLatest

@Composable
fun SvmApp(model: AppModel, activity: FragmentActivity) {
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Box {
            val key = model.recoveryKey
            when {
                model.phase == Phase.Loading -> Unit
                model.phase == Phase.Setup -> SetupScreen(model)
                // Also after the vault locked itself while the key was being put away.
                key != null && model.phase == Phase.Open -> RecoveryKeyScreen(key, model, activity)
                else -> BehindDoor(model, activity) { OpenVault(model, activity) }
            }
            val isOpen = model.phase == Phase.Open && key == null
            Messages(
                model,
                // At the top while there is a password to type: below, it would cover the button above the keyboard.
                if (!isOpen) Modifier.align(Alignment.TopCenter).statusBarsPadding()
                else Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .imePadding()
                    // Above the bar of the main screens and the button for adding.
                    .padding(bottom = model.bottomBar),
            )
        }
    }
}

/** What the model has to say, one line at a time. */
@Composable
fun Messages(model: AppModel, modifier: Modifier = Modifier) {
    val snackbar = remember { SnackbarHostState() }
    val undo = stringResource(R.string.undo)
    LaunchedEffect(model) {
        // A newer message takes the place of the last one.
        model.messages.collectLatest { message ->
            val result = snackbar.showSnackbar(
                message.text,
                undo.takeIf { message.undo != null },
                duration = if (message.undo != null) SnackbarDuration.Long else SnackbarDuration.Short,
            )
            if (result == SnackbarResult.ActionPerformed) message.undo?.invoke()
        }
    }
    LaunchedEffect(model.phase) {
        // Nothing can be taken back while the vault is locked.
        if (snackbar.currentSnackbarData?.visuals?.actionLabel != null) snackbar.currentSnackbarData?.dismiss()
    }
    SnackbarHost(snackbar, modifier)
}

private val AppModel.bottomBar
    @Composable get() = when {
        !screens.last().isMain -> 0.dp
        screens.last() == Screen.Items && canAdd -> if (isShort()) 72.dp else 152.dp
        else -> if (isShort()) 0.dp else 80.dp
    }

private val Screen.isMain get() = this == Screen.Items || this == Screen.Sync || this == Screen.Settings

@Composable
private fun OpenVault(model: AppModel, activity: FragmentActivity) {
    BackHandler(model.screens.size > 1) { model.back() }
    // Keeps the place in the list while an item is open.
    val states = rememberSaveableStateHolder()
    AnimatedContent(
        model.screens.last() to model.screens.size,
        transitionSpec = {
            val (from, depth) = initialState
            val (to, newDepth) = targetState
            if (from.isMain && to.isMain) {
                fadeIn(tween(180)) togetherWith fadeOut(tween(90))
            } else {
                val side = if (newDepth > depth) 1 else -1
                (slideInHorizontally(tween(260)) { side * it / 6 } + fadeIn(tween(200))) togetherWith
                    (slideOutHorizontally(tween(260)) { -side * it / 6 } + fadeOut(tween(120)))
            }
        },
        contentKey = { it.first },
        label = "screen",
    ) { (screen, _) ->
        states.SaveableStateProvider(screen.toString()) {
            when (screen) {
                Screen.Items -> ItemsScreen(model)
                is Screen.Detail -> DetailScreen(model, screen.id)
                is Screen.Edit -> EditScreen(model, screen)
                Screen.Sync -> SyncScreen(model)
                Screen.Settings -> SettingsScreen(model, activity)
                Screen.Vaults -> VaultsScreen(model)
            }
        }
    }
    SyncDialogs(model)
}
