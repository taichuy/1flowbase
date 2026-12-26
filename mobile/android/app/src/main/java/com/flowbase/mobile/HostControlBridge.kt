package com.flowbase.mobile

import org.json.JSONObject

/** Not a device RPC port. Only the platform bootstrap consumes this channel. */
class HostControlBridge(private val state: HostState, private val back: HostBackDispatcher) {
    private var post: ((JSONObject) -> Unit)? = null
    private var document = -1

    fun close() {
        back.cancel()
        post = null
    }

    fun attach(id: Int, send: (JSONObject) -> Unit) {
        document = id
        post = send
        snapshot()
    }

    fun receive(data: JSONObject) {
        if (post == null || data.optInt("documentId", -1) != document) return
        when (data.optString("type")) {
            "host.ack" -> state.ack(data.optLong("pressureSeq", -1))
            "app.back.result" -> back.reply(data.optLong("requestId", -1), data.opt("handled") == true)
        }
    }

    private fun send(message: JSONObject): Boolean {
        val deliver = post ?: return false
        deliver(message.put("protocolVersion", 1).put("documentId", document))
        return true
    }
    fun requestBack() = back.request { id ->
        send(JSONObject().put("type", "app.back").put("requestId", id))
    }
    fun snapshot() {
        if (post == null) return
        val value = JSONObject().put("foreground", state.foreground).put("settingsVisible", state.settingsVisible)
            .put("resumeSeq", state.resumeSeq)
            .put("network", JSONObject().put("online", state.online ?: JSONObject.NULL).put("networkSeq", state.networkSeq))
            .put("memory", JSONObject().put("pressure", state.pressure.name.lowercase()).put("pressureSeq", state.pressureSeq))
        send(JSONObject().put("type", "host.snapshot").put("seq", ++state.seq).put("state", value))
    }
}
