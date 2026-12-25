package com.arcade.browser

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Unlocking the wallet with what the phone has: fingerprint, face, or (Android 11 and later) its own PIN, pattern or
 * password. The wallet's password is kept encrypted with a key that never leaves the phone's secure hardware, and which
 * that hardware uses only right after such a check: without one, not even this app can read it.
 */
class Bio(private val c: Context) {
    private val file = File(c.filesDir, "unlock")
    private val store by lazy { KeyStore.getInstance("AndroidKeyStore").apply { load(null) } }
    private var asking = false

    /** The phone's own PIN, pattern or password will do too. */
    val pin = Build.VERSION.SDK_INT >= 30

    /** The phone has something to check with, strong enough to guard a key (some phones' face unlock isn't). */
    @Suppress("DEPRECATION")
    fun can(): Boolean = when {
        Build.VERSION.SDK_INT >= 30 -> c.getSystemService(BiometricManager::class.java).canAuthenticate(BIOMETRIC_STRONG or DEVICE_CREDENTIAL) == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT == 29 -> c.getSystemService(BiometricManager::class.java).canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT == 28 -> c.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT) && c.getSystemService(KeyguardManager::class.java).isDeviceSecure
        else -> false
    }

    fun on() = file.exists() && runCatching { store.containsAlias(KEY) }.getOrDefault(false)

    fun clear() {
        file.delete()
        runCatching { store.deleteEntry(KEY) }
    }

    /** Keeps `password` behind the phone's check (asked now). */
    fun keep(w: Activity, password: String, done: (String?) -> Unit) {
        val cipher = try {
            clear()
            Cipher.getInstance(KIND).apply { init(Cipher.ENCRYPT_MODE, make()) }
        } catch (e: Exception) {
            clear()
            return done("This phone has no fingerprint, face or screen lock strong enough for the wallet.")
        }
        ask(w, "Turn on quick unlock", cipher) { c, err ->
            if (c == null) { clear(); return@ask done(err) }
            done(runCatching {
                val sealed = c.doFinal(password.toByteArray())
                file.writeBytes(byteArrayOf(c.iv.size.toByte()) + c.iv + sealed)
            }.exceptionOrNull()?.let { clear(); "It couldn't be turned on." })
        }
    }

    /** The password, after the phone's check: for the engine, never for a page. */
    fun open(w: Activity, done: (String?, String?) -> Unit) {
        val gone = "The phone's screen lock changed. Type your wallet password, then turn quick unlock on again."
        val (cipher, sealed) = try {
            val b = file.readBytes()
            val n = b[0].toInt()
            val key = store.getKey(KEY, null) as SecretKey
            Cipher.getInstance(KIND).apply { init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, b, 1, n)) } to b.copyOfRange(1 + n, b.size)
        } catch (e: Exception) {
            // (Its key is gone for good. Anything else may pass: the password still works meanwhile.)
            if (e is KeyPermanentlyInvalidatedException || !on()) clear()
            return done(null, if (on()) "Quick unlock didn't answer: type your wallet password." else gone)
        }
        ask(w, "Unlock your wallet", cipher) { c, err ->
            if (c == null) return@ask done(null, err)
            val p = runCatching { String(c.doFinal(sealed)) }.getOrNull()
            done(p, if (p == null) "Quick unlock didn't work: type your wallet password." else null)
        }
    }

    private fun make(): SecretKey {
        val s = KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            // Each use needs a check of its own.
            .setUserAuthenticationRequired(true)
        if (pin) s.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(s.build()) }.generateKey()
    }

    /** The phone's own box. An empty error: the user closed it. */
    private fun ask(w: Activity, title: String, cipher: Cipher, done: (Cipher?, String?) -> Unit) {
        if (Build.VERSION.SDK_INT < 28 || asking) return done(null, "")
        asking = true
        fun end(c: Cipher?, err: String?) {
            if (!asking) return
            asking = false
            done(c, err)
        }
        val b = BiometricPrompt.Builder(w).setTitle(title)
        if (pin) b.setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL)
        else b.setNegativeButton("Use password", w.mainExecutor) { _, _ -> end(null, "") }
        runCatching {
            b.build().authenticate(BiometricPrompt.CryptoObject(cipher), CancellationSignal(), w.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(r: BiometricPrompt.AuthenticationResult) = end(r.cryptoObject?.cipher, "It didn't work.")

                override fun onAuthenticationError(code: Int, why: CharSequence?) =
                    end(null, if (code == BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED || code == BiometricPrompt.BIOMETRIC_ERROR_CANCELED) "" else why?.toString().orEmpty())
            })
        }.onFailure { end(null, "The phone couldn't check: type your wallet password.") }
    }

    private companion object {
        const val KEY = "wallet-unlock"
        const val KIND = "AES/GCM/NoPadding"
    }
}
