package io.github.hephaestus.svm

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.provider.Settings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import uniffi.svm_mobile.ComputerLink
import uniffi.svm_mobile.SyncPreview
import uniffi.svm_mobile.VaultException

/** How far a sync with a computer on the same network is. */
sealed interface ComputerSync {
    data object Connecting : ComputerSync

    /** The computer shows [code] too and asks its user, who is to compare them. */
    data class Asking(val code: String) : ComputerSync
    data object Reading : ComputerSync
    data class Reviewing(val preview: SyncPreview) : ComputerSync
    data object Finishing : ComputerSync
    data class Failed(val reason: String) : ComputerSync
}

/** Connects to the computer whose QR code holds [ticket]. Hang up in the end. */
suspend fun connectToComputer(context: Context, ticket: String): ComputerLink {
    val link = withContext(Dispatchers.IO + NonCancellable) { connect(context, ticket) }
    try {
        // Cancelled meanwhile: nobody else would hang up.
        currentCoroutineContext().ensureActive()
    } catch (e: Exception) {
        link.hangUp()
        throw e
    }
    return link
}

private fun connect(context: Context, ticket: String): ComputerLink {
    val manager = context.getSystemService(ConnectivityManager::class.java)
    val name = nameOf(context)
    var problem: VaultException? = null
    for (network in networks(manager)) {
        // This is all the app ever connects to, so all of it may go this way.
        if (network != null && !manager.bindProcessToNetwork(network)) continue
        try {
            return ComputerLink.connect(ticket, name)
        } catch (e: VaultException.Failed) {
            problem = e
        } finally {
            manager.bindProcessToNetwork(null)
        }
    }
    throw checkNotNull(problem)
}

/**
 * Wi-Fi first, by name: a phone prefers mobile data when the Wi-Fi has no Internet, or a VPN,
 * and neither leads to the computer. Then `null`, whatever Android chooses, which also
 * reaches computers on the hotspot of this phone.
 */
@Suppress("DEPRECATION")
private fun networks(manager: ConnectivityManager): List<Network?> {
    val local = manager.allNetworks.filter { network ->
        val able = manager.getNetworkCapabilities(network)
        able != null && !able.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
            (able.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || able.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
    }
    return if (manager.activeNetwork in local && local.size == 1) local else local + null
}

/** What the computer calls this phone when it asks its user. */
private fun nameOf(context: Context): String =
    Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf(String::isNotBlank) ?: Build.MODEL
