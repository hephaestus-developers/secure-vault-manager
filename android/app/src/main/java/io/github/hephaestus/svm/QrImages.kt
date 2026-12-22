package io.github.hephaestus.svm

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.annotation.StringRes
import java.io.IOException
import uniffi.svm_mobile.InternalException
import uniffi.svm_mobile.VaultException
import uniffi.svm_mobile.readSyncQr
import uniffi.svm_mobile.readTotpQr

/** What a picture turned out to hold. */
sealed interface QrResult<out T> {
    data class Found<T>(val value: T) : QrResult<T>

    /** A QR code, but for something else. */
    data object Foreign : QrResult<Nothing>
    data object None : QrResult<Nothing>
}

/** What a QR code is scanned for: how to read it, what to ask for, and what to say to another one. */
class QrKind<T : Any>(@StringRes val text: Int, @StringRes val foreign: Int, val read: (ByteArray, UInt, UInt) -> T?) {
    companion object {
        /** The 2FA code of a website. */
        val Totp = QrKind(R.string.scan_text, R.string.scan_foreign, ::readTotpQr)

        /** What the desktop app shows for syncing. */
        val Computer = QrKind(R.string.scan_computer_text, R.string.scan_computer_foreign, ::readSyncQr)
    }
}

/** Looks for a code in a grey picture. Takes a moment, so not for the main thread. */
fun <T : Any> readQr(kind: QrKind<T>, pixels: ByteArray, width: Int, height: Int): QrResult<T> = try {
    kind.read(pixels, width.toUInt(), height.toUInt())?.let { QrResult.Found(it) } ?: QrResult.None
} catch (_: VaultException) {
    QrResult.Foreign
} catch (_: InternalException) {
    // The reader gave up on this picture; the next one may do.
    QrResult.None
}

/** Looks for a code in a picture the user chose, such as a screenshot. */
fun <T : Any> readQr(kind: QrKind<T>, context: Context, uri: Uri): QrResult<T> {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    decode(context, uri, size)
    if (size.outWidth <= 0 || size.outHeight <= 0) return QrResult.None
    var sample = 1
    while (maxOf(size.outWidth, size.outHeight) / sample > MAX_SIDE) sample *= 2
    // Half the size evens out the grain of a photo.
    for (step in listOf(sample, sample * 2)) {
        val bitmap = decode(context, uri, BitmapFactory.Options().apply { inSampleSize = step }) ?: return QrResult.None
        val result = readQr(kind, greyOf(bitmap), bitmap.width, bitmap.height)
        bitmap.recycle()
        if (result != QrResult.None) return result
    }
    return QrResult.None
}

private const val MAX_SIDE = 4096

private fun decode(context: Context, uri: Uri, options: BitmapFactory.Options): Bitmap? = try {
    context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
} catch (_: IOException) {
    null
} catch (_: SecurityException) {
    null
}

private fun greyOf(bitmap: Bitmap): ByteArray {
    val width = bitmap.width
    val grey = ByteArray(width * bitmap.height)
    val row = IntArray(width)
    for (y in 0 until bitmap.height) {
        bitmap.getPixels(row, 0, width, 0, y, width, 1)
        for (x in 0 until width) grey[y * width + x] = greyOf(row[x]).toByte()
    }
    return grey
}

/** How bright a colour is on white paper, from 0 to 255. */
fun greyOf(colour: Int): Int {
    val alpha = colour ushr 24
    val grey = (299 * (colour shr 16 and 0xFF) + 587 * (colour shr 8 and 0xFF) + 114 * (colour and 0xFF)) / 1000
    return (grey * alpha + 255 * (255 - alpha)) / 255
}
