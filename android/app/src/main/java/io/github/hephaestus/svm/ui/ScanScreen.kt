package io.github.hephaestus.svm.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.compose.CameraXViewfinder
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceRequest
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.viewfinder.core.ImplementationMode
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import io.github.hephaestus.svm.QrKind
import io.github.hephaestus.svm.QrResult
import io.github.hephaestus.svm.R
import io.github.hephaestus.svm.readQr
import java.util.concurrent.Executors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class Sight { Asking, Live, Refused, Missing }

private fun mayUseCamera(context: Context) =
    ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

/** Reads a QR code with the camera, or from a picture. Pictures are not kept. */
@Composable
fun <T : Any> ScanDialog(model: AppModel, kind: QrKind<T>, onFound: (T) -> Unit, onDismiss: () -> Unit) =
    Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val view = LocalView.current
        LaunchedEffect(view) {
            // Light on the picture of the camera, whatever the theme.
            val window = (view.parent as? DialogWindowProvider)?.window ?: return@LaunchedEffect
            WindowCompat.getInsetsController(window, view).run {
                isAppearanceLightStatusBars = false
                isAppearanceLightNavigationBars = false
            }
        }
        Scanner(model, kind, onFound, onDismiss)
    }

@Composable
private fun <T : Any> Scanner(model: AppModel, kind: QrKind<T>, onFound: (T) -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    var sight by remember {
        mutableStateOf(
            when {
                !context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) -> Sight.Missing
                mayUseCamera(context) -> Sight.Live
                else -> Sight.Asking
            },
        )
    }
    var problem by remember { mutableStateOf<Int?>(null) }
    var done by remember { mutableStateOf(false) }
    val take = { result: QrResult<T>, isPicture: Boolean ->
        when (result) {
            // The camera may see the code again before this closes.
            is QrResult.Found -> if (!done) {
                done = true
                onFound(result.value)
            }
            QrResult.Foreign -> problem = kind.foreign
            QrResult.None -> if (isPicture) problem = R.string.scan_nothing
        }
    }

    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        sight = if (granted) Sight.Live else Sight.Refused
    }
    LaunchedEffect(Unit) { if (sight == Sight.Asking) permission.launch(Manifest.permission.CAMERA) }
    LifecycleResumeEffect(Unit) {
        // Back from the settings of the phone.
        if (sight == Sight.Refused && mayUseCamera(context)) sight = Sight.Live
        onPauseOrDispose { }
    }

    val scope = rememberCoroutineScope()
    val picture = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            problem = null
            scope.launch { take(withContext(Dispatchers.Default) { readQr(kind, context, uri) }, true) }
        }
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (sight == Sight.Live) Camera(kind, { take(it, false) }, onFailed = { sight = Sight.Missing })
        // Keeps the title readable over a white page.
        Box(Modifier.fillMaxWidth().height(140.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.7f), Color.Transparent))))
        val frame = @Composable { modifier: Modifier ->
            BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
                if (sight == Sight.Live) Frame(Modifier.size(minOf(maxWidth, maxHeight, 320.dp) * 0.85f))
            }
        }
        val panel = @Composable { modifier: Modifier ->
            Column(
                modifier.background(PANEL, MaterialTheme.shapes.extraLarge).verticalScroll(rememberScrollState()).padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                val text = problem ?: when (sight) {
                    Sight.Refused -> R.string.scan_refused
                    Sight.Missing -> R.string.scan_no_camera
                    else -> kind.text
                }
                Text(
                    stringResource(text),
                    Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                    color = Color.White,
                    textAlign = TextAlign.Center,
                )
                if (sight == Sight.Refused) {
                    BigButton(stringResource(R.string.open_settings), enabled = true, busy = false) {
                        model.session.expectResult()
                        context.startActivity(
                            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                        )
                    }
                }
                BigButton(stringResource(R.string.scan_picture), enabled = !done, busy = false) {
                    model.session.expectResult()
                    picture.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
            }
        }
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconAction(R.drawable.ic_back, R.string.back, Color.White, onDismiss)
                Text(
                    stringResource(R.string.scan_qr),
                    Modifier.padding(start = 8.dp).semantics { heading() },
                    color = Color.White,
                    style = MaterialTheme.typography.titleLarge,
                )
            }
            if (isShort()) {
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                    frame(Modifier.weight(1f).fillMaxHeight())
                    panel(Modifier.weight(1f).padding(16.dp))
                }
            } else {
                frame(Modifier.weight(1f).fillMaxWidth())
                panel(Modifier.padding(16.dp).fillMaxWidth())
            }
        }
    }
}

private val PANEL = Color(0xCC17212B)

/** Where to hold the code. The whole picture is searched, so it need not fit exactly. */
@Composable
private fun Frame(modifier: Modifier) = Canvas(modifier) {
    val width = 4.dp.toPx()
    val radius = 20.dp.toPx()
    // Only the corners: a quarter circle and a short line on both of its ends, four times around.
    val straight = size.width - width - 2 * radius
    val side = straight + (Math.PI / 2).toFloat() * radius
    val line = 24.dp.toPx().coerceAtMost(straight / 2)
    val corner = side - straight + 2 * line
    val dashes = PathEffect.dashPathEffect(floatArrayOf(corner, side - corner), side - (straight - line))
    // The dark rim keeps it in sight on the white paper around a code.
    for ((colour, thick) in listOf(Color.Black.copy(alpha = 0.55f) to width * 2, Color.White to width)) {
        drawRoundRect(
            colour,
            Offset(width / 2, width / 2),
            androidx.compose.ui.geometry.Size(size.width - width, size.height - width),
            CornerRadius(radius),
            Stroke(thick, cap = StrokeCap.Round, pathEffect = dashes),
        )
    }
}

@Composable
private fun <T : Any> Camera(kind: QrKind<T>, onResult: (QrResult<T>) -> Unit, onFailed: () -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val result by rememberUpdatedState(onResult)
    val failed by rememberUpdatedState(onFailed)
    var surface by remember { mutableStateOf<SurfaceRequest?>(null) }
    LaunchedEffect(owner) {
        val worker = Executors.newSingleThreadExecutor()
        val preview = Preview.Builder().build().apply { setSurfaceProvider { surface = it } }
        val analysis = ImageAnalysis.Builder()
            .setResolutionSelector(
                ResolutionSelector.Builder()
                    .setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
                    .build(),
            )
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .build()
        analysis.setAnalyzer(worker) { image ->
            val found = image.use { readQr(kind, greyOf(it), it.width, it.height) }
            if (found != QrResult.None) launch { result(found) }
        }
        var provider: ProcessCameraProvider? = null
        try {
            provider = ProcessCameraProvider.awaitInstance(context)
            val back = CameraSelector.DEFAULT_BACK_CAMERA
            val selector = if (provider.hasCamera(back)) back else CameraSelector.DEFAULT_FRONT_CAMERA
            provider.bindToLifecycle(owner, selector, preview, analysis)
            awaitCancellation()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            // Every maker's camera fails in its own way; a picture still does.
            failed()
        } finally {
            provider?.unbind(preview, analysis)
            analysis.clearAnalyzer()
            worker.shutdown()
        }
    }
    // Drawn with the rest of the dialog instead of in a window of its own behind it.
    val picture = surface
    if (picture != null) {
        CameraXViewfinder(picture, Modifier.fillMaxSize(), implementationMode = ImplementationMode.EMBEDDED)
    } else {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator(color = Color.White) }
    }
}

/** The brightness of the picture, without the padding at the end of its rows. */
private fun greyOf(image: ImageProxy): ByteArray {
    val plane = image.planes[0]
    val grey = ByteArray(image.width * image.height)
    for (y in 0 until image.height) {
        plane.buffer.position(y * plane.rowStride)
        plane.buffer.get(grey, y * image.width, image.width)
    }
    return grey
}
