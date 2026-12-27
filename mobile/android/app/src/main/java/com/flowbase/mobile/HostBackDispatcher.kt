package com.flowbase.mobile

import android.os.Handler
import android.os.Looper

class HostBackDispatcher(private val trace: (String) -> Unit, private val fallback: () -> Unit) {
    private val handler = Handler(Looper.getMainLooper())
    private var sequence = 0L
    private var pending: Long? = null
    private val timeout = Runnable {
        pending?.let { trace("back timeout id=$it"); reply(it, false) }
    }
    fun request(send: (Long) -> Boolean) {
        if (pending != null) return
        val id = ++sequence
        pending = id
        if (send(id)) {
            trace("back sent id=$id")
            handler.postDelayed(timeout, 150)
        } else reply(id, false)
    }
    fun reply(id: Long, handled: Boolean) {
        if (id != pending) return
        trace("back result id=$id handled=$handled")
        cancel()
        if (!handled) fallback()
    }
    fun cancel() {
        handler.removeCallbacks(timeout)
        pending = null
    }
}
