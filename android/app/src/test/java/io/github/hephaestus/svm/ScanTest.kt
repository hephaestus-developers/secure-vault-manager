package io.github.hephaestus.svm

import io.github.hephaestus.svm.ui.Draft
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.svm_mobile.TotpSetup

class ScanTest {
    private val scanned = TotpSetup("JBSWY3DPEHPK3PXP", "GitHub", "octocat")

    @Test
    fun aScannedCodeNamesANewLogin() {
        val item = Draft(ItemDocument.new(ItemType.Login, "")).apply { take(scanned) }.applied()
        assertEquals(listOf("JBSWY3DPEHPK3PXP", "GitHub", "octocat"), listOf(item["totpSecret"], item["title"], item["username"]))
    }

    @Test
    fun aScannedCodeKeepsWhatIsThere() {
        val login = ItemDocument.new(ItemType.Login, "").also {
            it["title"] = "Work"
            it["username"] = "me@example.com"
        }
        val item = Draft(login).apply { take(scanned) }.applied()
        assertEquals(listOf("JBSWY3DPEHPK3PXP", "Work", "me@example.com"), listOf(item["totpSecret"], item["title"], item["username"]))
    }

    @Test
    fun coloursTurnGreyOnWhitePaper() {
        assertEquals(0, greyOf(0xFF000000.toInt()))
        assertEquals(255, greyOf(0xFFFFFFFF.toInt()))
        // Nothing drawn is white.
        assertEquals(255, greyOf(0))
        assertEquals(76, greyOf(0xFFFF0000.toInt()))
    }
}
