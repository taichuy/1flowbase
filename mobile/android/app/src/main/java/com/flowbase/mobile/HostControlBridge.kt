package com.flowbase.mobile

import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.webkit.WebMessage
import android.webkit.WebMessagePort
import android.webkit.WebView
import org.json.JSONObject

/** Not a device RPC port. Only the platform bootstrap consumes this channel. */
class HostControlBridge(private val state: HostState, private val back: HostBackDispatcher) {
    private val handler = Handler(Looper.getMainLooper())
    private var port: WebMessagePort? = null
    private var ready = false
    private var document = -1
    fun close() {
        handler.removeCallbacksAndMessages(null)
        back.cancel()
        ready = false
        runCatching { port?.close() }
        port = null
    }
    fun attach(web: WebView, origin: String, id: Int) {
        if (port != null || !sameSite(origin, web.url)) return
        document = id
        fun offer(attempt: Int) {
            if (!sameSite(origin, web.url)) return
            val (local, remote) = web.createWebMessageChannel()
            port = local
            local.setWebMessageCallback(object : WebMessagePort.WebMessageCallback() {
                override fun onMessage(channel: WebMessagePort, message: WebMessage) {
                    if (port !== local || !sameSite(origin, web.url)) return
                    val data = runCatching { JSONObject(message.data ?: return) }.getOrNull() ?: return
                    if (data.optInt("protocolVersion") != 1) return
                    if (data.optString("type") == "host.ready" && !ready) {
                        ready = true
                        snapshot()
                        return
                    }
                    if (!ready || data.optInt("documentId", -1) != id) return
                    when (data.optString("type")) {
                        "host.ack" -> state.ack(data.optLong("pressureSeq", -1))
                        "app.back.result" -> back.reply(data.optLong("requestId", -1), data.opt("handled") == true)
                    }
                }
            })
            web.postWebMessage(WebMessage("1flowbase.host.v1", arrayOf(remote)), Uri.parse(origin))
            if (attempt < 2) handler.postDelayed({
                if (!ready && port === local) { close(); offer(attempt + 1) }
            }, 750L * (attempt + 1))
        }
        offer(0)
    }
    private fun send(message: JSONObject): Boolean {
        val local = port ?: return false
        if (!ready) return false
        return runCatching {
            local.postMessage(WebMessage(message.put("protocolVersion", 1).put("documentId", document).toString()))
        }.isSuccess
    }
    fun requestBack() = back.request { id ->
        send(JSONObject().put("type", "app.back").put("requestId", id))
    }
    fun snapshot() {
        val value = JSONObject().put("foreground", state.foreground).put("settingsVisible", state.settingsVisible)
            .put("resumeSeq", state.resumeSeq)
            .put("network", JSONObject().put("online", state.online ?: JSONObject.NULL).put("networkSeq", state.networkSeq))
            .put("memory", JSONObject().put("pressure", state.pressure.name.lowercase()).put("pressureSeq", state.pressureSeq))
        send(JSONObject().put("type", "host.snapshot").put("seq", ++state.seq).put("state", value))
    }
}
