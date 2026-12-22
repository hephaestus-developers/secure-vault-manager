package io.github.hephaestus.svm

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.suspendCancellableCoroutine
import uniffi.svm_mobile.VaultException
import java.security.GeneralSecurityException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Why the fingerprint could not be asked for, in words Android chose for the user. */
class BiometricProblem(message: String) : Exception(message)

/** What Android reports when the user, or the app going away, ended the question. */
private val CANCELLED = setOf(
    BiometricPrompt.ERROR_USER_CANCELED,
    BiometricPrompt.ERROR_NEGATIVE_BUTTON,
    BiometricPrompt.ERROR_CANCELED,
    BiometricPrompt.ERROR_TIMEOUT,
)

/**
 * Keeps the key for unlocking with a fingerprint, encrypted with a key of the Android
 * Keystore. That key works only for one [Cipher] right after a fingerprint was accepted,
 * and never again once fingerprints are added.
 */
class BiometricKeyStore(private val context: Context) : uniffi.svm_mobile.KeyStore {
    private val prefs = context.getSharedPreferences("biometric", Context.MODE_PRIVATE)

    /** What the user just approved, for one use. */
    @Volatile
    private var approved: Cipher? = null

    fun isAvailable() =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    /**
     * Asks for the fingerprint, to store the key ([encrypt]) or to read it. `false` when the
     * user cancels. Throws when the Keystore no longer has a usable key, and a [BiometricProblem]
     * when the sensor refuses, such as after too many attempts.
     */
    suspend fun approve(activity: FragmentActivity, encrypt: Boolean): Boolean {
        val cipher = if (encrypt) encryptCipher() else decryptCipher()
        approved = ask(activity, cipher) ?: return false
        return true
    }

    override fun set(account: String, secret: String) = guarded {
        val cipher = takeApproved()
        val sealed = cipher.doFinal(secret.toByteArray())
        prefs.edit(commit = true) { putString(account, encode(cipher.iv) + ":" + encode(sealed)) }
    }

    override fun get(account: String): String = guarded {
        val stored = prefs.getString(account, null) ?: throw VaultException.NotFound("No stored key")
        String(takeApproved().doFinal(decode(stored.substringAfter(':'))))
    }

    override fun delete(account: String) = guarded {
        prefs.edit(commit = true) { remove(account) }
        keyStore().deleteEntry(ALIAS)
    }

    private fun takeApproved(): Cipher {
        val cipher = approved ?: throw VaultException.Failed("The fingerprint was not checked")
        approved = null
        return cipher
    }

    private fun encryptCipher(): Cipher {
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
        if (Build.VERSION.SDK_INT >= 30) {
            spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(spec.build())
        return Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.ENCRYPT_MODE, generator.generateKey()) }
    }

    private fun decryptCipher(): Cipher {
        val iv = prefs.all.values.firstOrNull()?.toString()?.substringBefore(':')
        val key = keyStore().getKey(ALIAS, null) as SecretKey?
        if (iv == null || key == null) throw KeyPermanentlyInvalidatedException()
        return Cipher.getInstance(TRANSFORMATION).apply {
            init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, decode(iv)))
        }
    }

    private suspend fun ask(activity: FragmentActivity, cipher: Cipher): Cipher? =
        suspendCancellableCoroutine { waiting ->
            val callback = object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    if (waiting.isActive) waiting.resume(result.cryptoObject?.cipher)
                }

                override fun onAuthenticationError(code: Int, message: CharSequence) {
                    if (!waiting.isActive) return
                    if (code in CANCELLED) waiting.resume(null) else waiting.resumeWithException(BiometricProblem(message.toString()))
                }
            }
            val prompt = BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            val info = BiometricPrompt.PromptInfo.Builder()
                .setTitle(activity.getString(R.string.biometric_title))
                .setNegativeButtonText(activity.getString(R.string.use_password))
                .setAllowedAuthenticators(BIOMETRIC_STRONG)
                .setConfirmationRequired(false)
                .build()
            prompt.authenticate(info, BiometricPrompt.CryptoObject(cipher))
            waiting.invokeOnCancellation { activity.runOnUiThread { prompt.cancelAuthentication() } }
        }

    /** The vault expects its own exceptions; any other one would reach it as a defect. */
    private fun <T> guarded(work: () -> T): T = try {
        work()
    } catch (e: GeneralSecurityException) {
        throw VaultException.Failed("Android Keystore: ${e.message ?: e.javaClass.simpleName}")
    }

    private companion object {
        const val ALIAS = "vault-biometric"
        const val PROVIDER = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"

        fun keyStore(): java.security.KeyStore = java.security.KeyStore.getInstance(PROVIDER).apply { load(null) }
        fun encode(bytes: ByteArray): String = Base64.encodeToString(bytes, Base64.NO_WRAP)
        fun decode(text: String): ByteArray = Base64.decode(text, Base64.NO_WRAP)
    }
}
