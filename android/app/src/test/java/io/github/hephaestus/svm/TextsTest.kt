package io.github.hephaestus.svm

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TextsTest {
    @Test
    fun `finds words without their accents`() {
        assertEquals("ngan hang a chau", plain("Ngân hàng Á Châu"))
        assertEquals("dien luc", plain("Điện lực"))
        assertEquals("uoc mo", plain("Ước mơ"))
    }

    @Test
    fun `stores expiry dates with a slash`() {
        assertEquals(listOf("", "0", "08", "08/2", "08/29", "08/2029"), listOf("", "0", "08", "082", "0829", "082029").map(::expiryOf))
        assertEquals("0829", expiryDigits("08/29"))
        assertEquals("", expiryDigits(""))
        // Written by another device in its own way.
        assertNull(expiryDigits("8/29"))
        assertNull(expiryDigits("Aug 2029"))
    }
}
