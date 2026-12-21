package io.github.hephaestus.svm

import io.github.hephaestus.svm.autofill.FormField
import io.github.hephaestus.svm.autofill.findLogin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LoginFormTest {
    private val site = "https://example.com"

    private fun web(id: String, type: String, origin: String? = site, focused: Boolean = false, vararg more: Pair<String, String>) =
        FormField(id, origin, html = mapOf("type" to type, *more), isFocused = focused)

    private fun ids(vararg fields: FormField<String>) = findLogin(fields.toList())?.let { it.username?.id to it.password?.id }

    @Test
    fun `finds the usual login forms`() {
        assertEquals("u" to "p", ids(web("u", "text", focused = true), web("p", "password")))
        assertEquals("u" to "p", ids(web("s", "search"), web("u", "email"), web("p", "password", focused = true)))
        // Only the name on the first of two pages, only the password on the second.
        assertEquals("u" to null, ids(web("u", "text", focused = true, more = arrayOf("autocomplete" to "username webauthn"))))
        assertEquals(null to "p", ids(web("p", "password", focused = true)))
        // An app with hints, and one with nothing but names and input types.
        assertEquals("u" to "p", ids(FormField("u", null, hints = listOf("username")), FormField("p", null, hints = listOf("password"))))
        assertEquals("u" to "p", ids(FormField("u", null, name = "edit_login"), FormField("p", null, isPassword = true)))
    }

    @Test
    fun `leaves other fields alone`() {
        assertNull(ids(web("q", "search", focused = true)))
        assertNull(ids(web("name", "text", focused = true), web("city", "text")))
        assertNull(ids(web("code", "text", focused = true, more = arrayOf("autocomplete" to "one-time-code", "name" to "user_code"))))
        val new = web("new", "password", more = arrayOf("autocomplete" to "new-password"))
        assertEquals("u" to null, ids(web("u", "email", focused = true), new))
        assertEquals("u" to "old", ids(web("u", "email"), web("old", "password", focused = true), new))
    }

    @Test
    fun `never mixes a page with the frames in it`() {
        val evil = "https://evil.example"
        // The user is on the page, which embeds a frame of someone else.
        assertEquals("u" to "p", ids(web("u", "text", focused = true), web("p", "password"), web("theirs", "password", evil)))
        assertEquals("u" to null, ids(web("u", "email", focused = true), web("theirs", "password", evil)))
        // In the frame, only the frame counts, and it is the site asked for.
        val form = findLogin(listOf(web("u", "text"), web("p", "password"), web("theirs", "password", evil, focused = true)))
        assertEquals(evil, form?.origin)
        assertEquals("theirs", form?.password?.id)
        assertNull(form?.username)
    }
}
