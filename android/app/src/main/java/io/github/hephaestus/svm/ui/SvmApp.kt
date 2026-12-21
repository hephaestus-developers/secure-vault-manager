package io.github.hephaestus.svm.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.fragment.app.FragmentActivity

@Composable
fun SvmApp(model: AppModel, activity: FragmentActivity) {
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(model) {
        model.messages.collect { text ->
            snackbar.currentSnackbarData?.dismiss()
            snackbar.showSnackbar(text)
        }
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Box {
            val key = model.recoveryKey
            when {
                model.phase == Phase.Loading -> Unit
                model.phase == Phase.Setup -> SetupScreen(model)
                model.phase == Phase.Locked -> UnlockScreen(model, activity)
                key != null -> RecoveryKeyScreen(key, model)
                else -> OpenVault(model, activity)
            }
            SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding().imePadding())
        }
    }
}

@Composable
private fun OpenVault(model: AppModel, activity: FragmentActivity) {
    BackHandler(model.screens.size > 1) { model.back() }
    when (val screen = model.screens.last()) {
        Screen.Items -> ItemsScreen(model)
        is Screen.Detail -> DetailScreen(model, screen.id)
        is Screen.Edit -> EditScreen(model, screen)
        Screen.Sync -> SyncScreen(model)
        Screen.Settings -> SettingsScreen(model, activity)
    }
    SyncDialogs(model)
}
