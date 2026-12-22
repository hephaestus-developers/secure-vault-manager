package io.github.hephaestus.svm.ui

import android.animation.ValueAnimator
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import io.github.hephaestus.svm.R

/** The vault door of the lock screen: two leaves and a round lock over the seam. */
class Door(isOpen: Boolean) {
    var motion by mutableStateOf(if (isOpen) DoorMotion.Open else DoorMotion.Closed)
        private set
    private var time by mutableFloatStateOf(0f)

    /** Changes with every frame: read it while drawing, not while composing. */
    val frame get() = motion.frame(time)

    val isClosed get() = motion != DoorMotion.Open && motion != DoorMotion.Opening && motion != DoorMotion.Closing

    /** The password is being checked. Never ends by itself. */
    suspend fun turn() {
        if (areAnimationsOn()) play(DoorMotion.Turning) else motion = DoorMotion.Closed
    }

    suspend fun open() {
        if (motion == DoorMotion.Open) return
        if (areAnimationsOn()) {
            val speed = if (motion == DoorMotion.Turning) DoorMotion.Turning.speed(time) else 0f
            play(DoorMotion.Releasing(frame.angle, speed))
            play(DoorMotion.Opening)
        }
        motion = DoorMotion.Open
    }

    /** Closes the door, or lets the lock settle back when it was not open. */
    suspend fun close() {
        if (areAnimationsOn()) {
            when (motion) {
                DoorMotion.Closed -> Unit
                DoorMotion.Turning -> play(DoorMotion.Returning(frame.angle))
                DoorMotion.Open, DoorMotion.Opening -> play(DoorMotion.Closing)
                else -> Unit
            }
        }
        motion = DoorMotion.Closed
    }

    private suspend fun play(next: DoorMotion) {
        time = 0f
        motion = next
        // The first frame also builds what the door uncovers, which takes longer than
        // the others. The time counts from the next one, so no motion is skipped.
        withFrameNanos {}
        val start = withFrameNanos { it }
        do time = withFrameNanos { it - start } / 1_000_000f while (frame.moving)
    }

    /** Off when the user asked the phone to remove animations. */
    private fun areAnimationsOn() = ValueAnimator.areAnimatorsEnabled()
}

/** Shows [content] while the vault is open, and the door in front of it otherwise and in between. */
@Composable
fun BehindDoor(model: AppModel, activity: FragmentActivity, reason: String? = null, content: @Composable () -> Unit) = Box(Modifier.fillMaxSize()) {
    val isOpen = model.phase == Phase.Open
    val door = remember { Door(isOpen) }
    // The vault is open a moment before its items are here: the lock turns until then.
    val unlocked by model.session.unlocked.collectAsState()
    val isChecking = !isOpen && (model.busy || unlocked)
    val focus = LocalFocusManager.current
    LaunchedEffect(isOpen, isChecking) {
        when {
            isOpen -> {
                if (door.motion != DoorMotion.Open) focus.clearFocus()
                door.open()
            }
            isChecking -> door.turn()
            else -> door.close()
        }
    }
    // Locking takes the vault off the screen at once, and only then closes the door.
    if (isOpen && (door.motion == DoorMotion.Opening || door.motion == DoorMotion.Open)) content()
    if (!isOpen || door.motion != DoorMotion.Open) {
        UnlockScreen(model, activity, door, reason)
        if (isOpen) Shield()
    }
}

/** Keeps taps from what is behind the moving door, and from the password panel. */
@Composable
private fun Shield() = Spacer(
    Modifier.fillMaxSize().pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
        }
    },
)

/** The door, with a panel under its lock. */
@Composable
fun DoorFront(door: Door, title: String, text: String, failed: Boolean, radius: Dp = 76.dp, content: @Composable ColumnScope.() -> Unit) = Box(Modifier.fillMaxSize()) {
    val scroll = rememberScrollState()
    // Lying on its side the phone has no room for the lock above the panel, only beside it.
    val short = isShort()
    Leaves(door, failed, radius, scroll, short)
    // Gone from the start of the slide, so that nothing but the vault can be found on the screen.
    if (door.motion == DoorMotion.Opening) return@Box
    Column(
        Modifier
            .align(Alignment.CenterEnd)
            .fillMaxWidth(if (short) 0.5f else 1f)
            .fillMaxHeight()
            .graphicsLayer { alpha = door.frame.panel }
            // Outside the scrolling part, so that the field with the cursor is scrolled into view.
            .imePadding()
            .verticalScroll(scroll)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Vertical + if (short) WindowInsetsSides.End else WindowInsetsSides.Horizontal))
            .padding(start = if (short) radius + 20.dp else 28.dp, end = if (short) 20.dp else 28.dp),
        verticalArrangement = if (short) Arrangement.Center else Arrangement.Top,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (!short) Spacer(Modifier.height(ABOVE + radius * 2 + 20.dp))
        val shape = MaterialTheme.shapes.extraLarge
        Column(
            Modifier
                .widthIn(max = 440.dp)
                .padding(top = if (short) 16.dp else 0.dp, bottom = if (short) 16.dp else 28.dp)
                .shadow(6.dp, shape)
                .background(MaterialTheme.colorScheme.background, shape)
                .border(1.dp, doorColors().edge, shape)
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
            Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
            content()
        }
    }
}

/** From the status bar to the lock. */
private val ABOVE = 44.dp

@Composable
private fun BoxScope.Leaves(door: Door, failed: Boolean, radius: Dp, scroll: ScrollState, short: Boolean) {
    Leaf(Modifier.align(Alignment.CenterEnd).graphicsLayer { translationX = size.width * door.frame.open }, isLeft = false)
    // Last, so the lock lies over the right leaf. It sticks out of its own leaf, which
    // therefore slides that much further to take it out of sight.
    Box(Modifier.fillMaxWidth(0.5f).fillMaxHeight().graphicsLayer { translationX = -(size.width + (radius + 8.dp).toPx()) * door.frame.open }) {
        Leaf(Modifier, isLeft = true, width = 1f)
        val top = WindowInsets.systemBars.asPaddingValues().calculateTopPadding() + ABOVE
        Lock(
            door,
            failed,
            // The lock belongs to the panel, which can be scrolled on a small screen.
            if (short) Modifier.align(Alignment.CenterEnd).offset(radius).size(radius * 2)
            else Modifier.align(Alignment.TopEnd).offset(radius, top).graphicsLayer { translationY = -scroll.value.toFloat() }.size(radius * 2),
        )
    }
}

/** One leaf: a raised panel with a bolt in each corner. */
@Composable
private fun Leaf(modifier: Modifier, isLeft: Boolean, width: Float = 0.5f) {
    val colors = doorColors()
    Box(
        modifier.fillMaxWidth(width).fillMaxHeight().background(colors.leaf).drawBehind {
            val x = if (isLeft) size.width - 0.5.dp.toPx() else 0.5.dp.toPx()
            drawLine(colors.edge, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx())
        },
    ) {
        Spacer(
            Modifier.fillMaxSize().systemBarsPadding().padding(12.dp).drawBehind {
                val corner = CornerRadius(16.dp.toPx())
                drawRoundRect(colors.panel, cornerRadius = corner)
                drawRoundRect(colors.edge, cornerRadius = corner, style = Stroke(1.dp.toPx()))
                val inset = 16.dp.toPx()
                for (x in listOf(inset, size.width - inset)) for (y in listOf(inset, size.height - inset)) drawCircle(colors.edge, 4.dp.toPx(), Offset(x, y))
            },
        )
    }
}

@Composable
private fun Lock(door: Door, failed: Boolean, modifier: Modifier) {
    val colors = doorColors()
    val rim = if (failed) MaterialTheme.colorScheme.error else colors.edge
    val ink = MaterialTheme.colorScheme.onSurfaceVariant
    val dial = painterResource(R.drawable.ic_vault_dial)
    Spacer(
        modifier.shadow(8.dp, CircleShape).background(colors.lock, CircleShape).drawWithCache {
            val line = 6.dp.toPx()
            val side = size.width - 2 * line - 4.dp.toPx()
            onDrawBehind {
                val frame = door.frame
                drawCircle(lerp(rim, colors.open, frame.unlocked), size.width / 2 - line / 2, style = Stroke(line))
                rotate(frame.angle) {
                    val gap = (size.width - side) / 2
                    drawContext.transform.translate(gap, gap)
                    with(dial) { draw(Size(side, side), colorFilter = ColorFilter.tint(lerp(ink, colors.open, frame.unlocked))) }
                }
            }
        },
    )
}
