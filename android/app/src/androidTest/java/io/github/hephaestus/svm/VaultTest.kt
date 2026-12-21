package io.github.hephaestus.svm

import android.net.Uri
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.svm_mobile.KeyStore
import uniffi.svm_mobile.SyncChangeKind
import uniffi.svm_mobile.SyncChoice
import uniffi.svm_mobile.Vault
import uniffi.svm_mobile.VaultException
import java.io.File

/** The app's own code against the real vault core. */
@RunWith(AndroidJUnit4::class)
class VaultTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val folder = File(context.cacheDir, "vault-test").apply { deleteRecursively(); mkdirs() }

    private object NoKeys : KeyStore {
        override fun set(account: String, secret: String) = throw VaultException.Failed("none")
        override fun get(account: String): String = throw VaultException.NotFound("none")
        override fun delete(account: String) = Unit
    }

    private fun vault(name: String) = Vault(File(folder, name).path, NoKeys).apply { create("Personal", "pw") }

    @After
    fun cleanUp() {
        folder.deleteRecursively()
    }

    /** A wrong JSON name would lose what the user typed without a word. */
    @Test
    fun everyFieldOfEveryKindIsStored() {
        val vault = vault("fields")
        for (type in ItemType.entries) {
            val item = ItemDocument.new(type, "personal")
            item["title"] = type.name
            item["notes"] = "note"
            val expected = type.fields.associate { field ->
                field.path to if (field.kind == FieldKind.Number) "123" else "value of ${field.path}"
            }
            expected.forEach { (path, value) -> item[path] = value }
            val saved = ItemDocument(vault.itemJson(vault.saveItemJson(item.toString())))
            assertEquals(type, saved.type)
            for ((path, value) in expected) {
                // Derived from the private key, which is not a real one here.
                if (path == "sshPublicKey" || path == "sshFingerprint") continue
                // Tidied by the vault: one space between words, a line end after a key.
                assertEquals("$type $path", value, saved[path].trim())
            }
        }
        assertEquals(ItemType.entries.size, vault.items().size)
    }

    @Test
    fun twoDevicesSyncThroughAFile() {
        val file = File(folder, "shared.svm").apply { createNewFile() }
        fun run(isNew: Boolean = false) = SyncRun(context, Uri.fromFile(file), isNew)
        fun edit(vault: Vault, id: String, password: String) {
            val item = ItemDocument(vault.itemJson(id))
            item["password"] = password
            vault.saveItemJson(item.toString())
        }

        val phone = vault("phone")
        val tablet = vault("tablet")
        val id = phone.saveItemJson(ItemDocument.new(ItemType.Login, "").also { it["title"] = "Mail" }.toString())
        run(isNew = true).let {
            assertTrue(it.preview(phone, "shared").isNew)
            it.apply(phone, emptyMap())
        }
        run().let {
            assertThrows(VaultException::class.java) { it.preview(tablet, "wrong") }
            assertEquals(SyncChangeKind.ADDED, it.preview(tablet, "shared").changes.single().kind)
            it.apply(tablet, emptyMap())
        }

        edit(phone, id, "phone")
        edit(tablet, id, "tablet")
        // Both looked at the file; the second to write has to look again.
        val late = run().also { it.preview(tablet, "") }
        run().let { it.preview(phone, ""); it.apply(phone, emptyMap()) }
        assertThrows(SyncFileChanged::class.java) { late.apply(tablet, emptyMap()) }
        run().let {
            assertEquals(SyncChangeKind.CONFLICT, it.preview(tablet, "").changes.single().kind)
            it.apply(tablet, mapOf(id to SyncChoice.THEIRS))
        }
        run().let { it.preview(phone, ""); it.apply(phone, emptyMap()) }
        for (vault in listOf(phone, tablet)) assertEquals("phone", vault.reveal(id, "password"))
    }
}
