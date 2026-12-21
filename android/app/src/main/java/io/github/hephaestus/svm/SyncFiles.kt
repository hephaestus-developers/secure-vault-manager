package io.github.hephaestus.svm

import android.content.Context
import android.content.Intent
import android.net.Uri
import uniffi.svm_mobile.SyncChoice
import uniffi.svm_mobile.SyncPreview
import uniffi.svm_mobile.SyncResult
import uniffi.svm_mobile.Vault
import java.io.IOException

/** The sync file changed between reading and writing it. */
class SyncFileChanged : IOException()

/** One run of syncing with a file the user picked: preview it, then apply. */
class SyncRun(private val context: Context, private val uri: Uri, private val isNew: Boolean) {
    private var read: ByteArray? = null

    fun preview(vault: Vault, password: String): SyncPreview {
        val bytes = readFile()
        read = bytes
        // The file picker creates an empty file for a new name.
        return vault.syncPreview(bytes.takeUnless { isNew && it.isEmpty() }, password)
    }

    fun apply(vault: Vault, choices: Map<String, SyncChoice>): SyncResult {
        // Another device may have written in the meantime; its edits must not be lost.
        if (!readFile().contentEquals(read)) throw SyncFileChanged()
        val result = vault.syncApply(choices)
        val file = result.file ?: return result
        writeFile(file)
        vault.syncSaved(uri.toString())
        return result
    }

    /** Lets the app open the file again after a restart. */
    fun keepAccess() {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        try {
            context.contentResolver.takePersistableUriPermission(uri, flags)
        } catch (_: SecurityException) {
            // Some providers grant access only for now; the file can be picked again.
        }
    }

    private fun readFile(): ByteArray =
        (context.contentResolver.openInputStream(uri) ?: throw IOException("No data")).use { it.readBytes() }

    /** A provider cannot replace a file in one step, so check what arrived and try twice. */
    private fun writeFile(bytes: ByteArray) {
        repeat(2) {
            val stream = context.contentResolver.openOutputStream(uri, "wt") ?: throw IOException("No access")
            stream.use { it.write(bytes) }
            if (readFile().contentEquals(bytes)) return
        }
        throw IOException("The file does not hold what was written")
    }
}
