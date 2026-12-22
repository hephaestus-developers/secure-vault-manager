package io.github.hephaestus.svm.ui

import kotlin.math.ceil
import kotlin.math.pow

// The times and curves of the desktop app, see `crates/svm-desktop/src/views/vault_door.rs`.
// Times are in milliseconds and angles in degrees.

/** One turn of the lock while the password is being checked. */
private const val TURN = 1200f

/** The lock getting up to that speed. */
private const val RAMP = 100f

/** The lock settling back after a failed attempt. */
private const val RETURN = 350f

/** The last spin once the vault is open, with the rim turning green. */
private const val RELEASE = 500f

/** The password panel fading. */
private const val FADE = 200f

/** The leaves sliding apart, after the spin. */
private const val OPENING = 650f

/** The leaves meeting again when the vault is locked. */
private const val CLOSE = 450f

/** The lock turning shut after that, with the rim losing its green. */
private const val LATCH = 350f

/** How the door looks at one moment. */
data class DoorFrame(
    val angle: Float = 0f,
    /** 0 for the resting rim colour, 1 for green. */
    val unlocked: Float = 0f,
    /** 0 closed, 1 fully open. */
    val open: Float = 0f,
    val panel: Float = 1f,
    /** Whether another frame will follow. */
    val moving: Boolean = false,
)

/** What the door is doing. */
sealed interface DoorMotion {
    /** How it looks after [time]. */
    fun frame(time: Float): DoorFrame

    data object Closed : DoorMotion {
        override fun frame(time: Float) = DoorFrame()
    }

    data object Open : DoorMotion {
        override fun frame(time: Float) = DoorFrame(unlocked = 1f, open = 1f, panel = 0f)
    }

    /** The password is being checked. */
    data object Turning : DoorMotion {
        override fun frame(time: Float) = DoorFrame(angle = angle(time) % 360, moving = true)

        private fun angle(time: Float) = if (time < RAMP) 360 / TURN * time * time / (2 * RAMP) else 360 / TURN * (time - RAMP / 2)

        /** In degrees per millisecond. */
        fun speed(time: Float) = 360 / TURN * (time / RAMP).coerceAtMost(1f)
    }

    /** It was wrong: back to the resting position, the short way round. */
    data class Returning(val from: Float) : DoorMotion {
        override fun frame(time: Float): DoorFrame {
            val t = progress(time, RETURN)
            val rest = if (from > 180) 360f else 0f
            return DoorFrame(angle = from + (rest - from) * easeOut(t), moving = t < 1)
        }
    }

    /** It was right: a last spin, with the rim turning green. */
    data class Releasing(val from: Float, val speed: Float) : DoorMotion {
        override fun frame(time: Float): DoorFrame {
            val t = progress(time, RELEASE)
            // At least half a turn more, ending upright.
            val distance = ceil((from + 180) / 360) * 360 - from
            // Starts as fast as the lock was turning and slows down to a stop.
            val turned = speed * RELEASE * t * (1 - t).pow(2) + distance * t * t * (3 - 2 * t)
            return DoorFrame(from + turned, unlocked = t, panel = 1 - progress(time, FADE), moving = t < 1)
        }
    }

    /** Then the leaves slide apart. */
    data object Opening : DoorMotion {
        override fun frame(time: Float): DoorFrame {
            val t = progress(time, OPENING)
            return DoorFrame(unlocked = 1f, open = easeInOut(t), panel = 0f, moving = t < 1)
        }
    }

    /** The vault was just locked: close, then turn shut, the other way round. */
    data object Closing : DoorMotion {
        override fun frame(time: Float): DoorFrame {
            val latch = progress(time - CLOSE, LATCH)
            return DoorFrame(
                angle = 360 * (1 - easeOut(latch)),
                unlocked = 1 - latch,
                open = 1 - easeInOut(progress(time, CLOSE)),
                panel = progress(time - CLOSE, FADE),
                moving = time < CLOSE + LATCH,
            )
        }
    }
}

private fun progress(time: Float, duration: Float) = (time / duration).coerceIn(0f, 1f)

private fun easeOut(t: Float) = 1 - (1 - t).pow(3)

private fun easeInOut(t: Float) = if (t < 0.5f) 4 * t.pow(3) else 1 - (2 - 2 * t).pow(3) / 2
