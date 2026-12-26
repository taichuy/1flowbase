package com.flowbase.mobile

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper

class HostNetworkMonitor(private val manager: ConnectivityManager, private val state: HostState,
                         private val changed: () -> Unit) : ConnectivityManager.NetworkCallback() {
    fun start() {
        manager.registerDefaultNetworkCallback(this, Handler(Looper.getMainLooper()))
        update(manager.activeNetwork)
    }
    fun close() = manager.unregisterNetworkCallback(this)
    private fun update(network: Network?) {
        if (state.network(network?.networkHandle)) changed()
    }
    override fun onAvailable(network: Network) = update(network)
    override fun onLost(network: Network) {
        if (state.lost(network.networkHandle)) changed()
    }
    override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
        if (manager.activeNetwork == network) update(network)
    }
}
