package io.github.hephaestus.svm

import io.github.hephaestus.svm.ui.DoorFrame
import io.github.hephaestus.svm.ui.DoorMotion
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same promises as the tests of the desktop's `vault_door.rs`. */
class DoorMotionTest {
    @Test
    fun `the door opens only after the lock has turned green`() {
        val release = DoorMotion.Releasing(from = 200f, speed = 0f)
        assertEquals(DoorFrame(angle = 200f, moving = true), release.frame(0f))
        assertEquals(DoorFrame(angle = 720f, unlocked = 1f, panel = 0f), release.frame(500f))

        // The slide takes over from there, upright and green.
        assertEquals(DoorFrame(unlocked = 1f, panel = 0f, moving = true), DoorMotion.Opening.frame(0f))
        assertTrue(DoorMotion.Opening.frame(300f).open in 0.01f..0.99f)
        assertEquals(DoorMotion.Open.frame(0f), DoorMotion.Opening.frame(650f))
    }

    @Test
    fun `locking closes the door before the lock loses its green`() {
        val start = DoorMotion.Closing.frame(0f)
        assertEquals(Triple(1f, 1f, 0f), Triple(start.open, start.unlocked, start.panel))
        assertTrue(DoorMotion.Closing.frame(225f).open in 0.01f..0.99f)
        val met = DoorMotion.Closing.frame(450f)
        assertEquals(0f to 1f, met.open to met.unlocked)
        // Ends exactly where the lock rests.
        assertEquals(DoorMotion.Closed.frame(0f), DoorMotion.Closing.frame(800f))
    }

    @Test
    fun `a failed attempt brings the lock back without green`() {
        // 90 degrees at full speed, less what getting up to it costs.
        assertEquals(75f, DoorMotion.Turning.frame(300f).angle, 0.1f)
        for ((from, rest) in listOf(90f to 0f, 270f to 360f)) {
            val end = DoorMotion.Returning(from).frame(350f)
            assertEquals(DoorFrame(angle = rest), end)
            assertFalse(end.moving)
        }
    }

    @Test
    fun `the lock keeps its speed when the door opens`() {
        val turning = DoorMotion.Turning
        val release = DoorMotion.Releasing(turning.frame(900f).angle, turning.speed(900f))
        val before = turning.frame(900f).angle - turning.frame(896f).angle
        val after = release.frame(4f).angle - release.frame(0f).angle
        assertEquals(before, after, 0.3f)
    }
}
