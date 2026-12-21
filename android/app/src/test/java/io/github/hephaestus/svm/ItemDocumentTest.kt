package io.github.hephaestus.svm

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ItemDocumentTest {
    private val stored = """{"id":"1","category":"login","title":"Mail","dbPort":0,"future":{"a":[1,2]},
        "passkeys":[{"credentialId":"c","rpId":"example.com"}],
        "customFields":[{"id":"f","label":"Tags","value":"a\nb","kind":"text","isList":true,"group":"x"}]}"""

    @Test
    fun `keeps what it does not know`() {
        val item = ItemDocument(stored)
        item["title"] = "New"
        item.ownFields = item.ownFields.map { it.copy(value = "c") }
        val json = JSONObject(item.toString())
        assertEquals("New", json.getString("title"))
        assertEquals("""{"a":[1,2]}""", json.getJSONObject("future").toString())
        assertEquals(listOf("example.com"), item.passkeySites)
        val field = json.getJSONArray("customFields").getJSONObject(0)
        assertEquals("c", field.getString("value"))
        assertTrue(field.getBoolean("isList"))
        assertEquals("x", field.getString("group"))
    }

    @Test
    fun `reads and writes nested fields and numbers`() {
        val item = ItemDocument.new(ItemType.Card, "personal")
        assertEquals("", item["cardDetails.pin"])
        item["cardDetails.pin"] = ""
        assertTrue("an empty field adds nothing", "cardDetails" !in item.toString())
        item["cardDetails.pin"] = "1234"
        assertEquals("1234", item["cardDetails.pin"])
        assertEquals("", ItemDocument(stored)["dbPort"])
        item["dbPort"] = "5432"
        assertEquals(5432, JSONObject(item.toString()).get("dbPort"))
    }

    @Test
    fun `knows every kind of item`() {
        // The 12 kinds of `docs/10`, without the old `passkey` kind.
        assertEquals(11, ItemType.entries.size)
    }
}
