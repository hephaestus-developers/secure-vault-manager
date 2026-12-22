package io.github.hephaestus.svm

import java.text.Normalizer

private val MARKS = Regex("\\p{Mn}+")

/** [text] in small letters without accents, so that `ngan hang` finds `Ngân hàng`. */
fun plain(text: String): String =
    // `đ` is a letter of its own, not a `d` with a mark.
    Normalizer.normalize(text, Normalizer.Form.NFD).replace(MARKS, "").lowercase().replace('đ', 'd')

/** Expiry dates are typed as digits only and stored as `08/29`. */
fun expiryOf(digits: String): String = if (digits.length <= 2) digits else digits.take(2) + "/" + digits.drop(2)

/** The digits of an expiry date; `null` when it was written in another way, which is then left alone. */
fun expiryDigits(expiry: String): String? =
    expiry.filter(Char::isDigit).takeIf { expiryOf(it) == expiry && it.length <= 6 }
