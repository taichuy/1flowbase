package com.flowbase.mobile

import org.json.JSONObject
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.WebExtension

class GeckoBridgePort(
    private val session: GeckoSession,
    private val origin: String,
    private val control: HostControlBridge,
    private val mobile: MobileBridge,
    private val trace: (String) -> Unit
) : WebExtension.MessageDelegate, WebExtension.PortDelegate {
    private var extension: WebExtension? = null
    private var active: WebExtension.Port? = null
    private var document = 0

    fun bind(extension: WebExtension) {
        this.extension = extension
        session.webExtensionController.setMessageDelegate(extension, this, "flowbase_host")
    }

    override fun onConnect(port: WebExtension.Port) {
        val sender = port.sender
        if (extension?.id != sender.webExtension.id || sender.session !== session || !sender.isTopLevel ||
            sender.environmentType != WebExtension.MessageSender.ENV_TYPE_CONTENT_SCRIPT ||
            !sameSite(origin, sender.url)) {
            port.disconnect()
            return
        }
        closeDocument()
        document++
        active = port
        port.setDelegate(this)
        for (channel in listOf("host", "mobile")) {
            port.postMessage(JSONObject().put("channel", channel).put("origin", origin))
        }
        mobile.attach { send(port, "mobile", it) }
    }

    override fun onPortMessage(message: Any, port: WebExtension.Port) {
        if (port !== active || message !is JSONObject) return
        val data = runCatching { JSONObject(message.getString("data")) }.getOrNull() ?: return
        when (message.optString("channel")) {
            "host" -> {
                if (data.optInt("protocolVersion") != 1) return
                val type = data.optString("type")
                if (type == "host.ready") {
                    trace("1flowbase.host.v1 host.ready document=$document")
                    control.attach(document) { send(port, "host", it) }
                } else {
                    if (type == "host.ack") trace("host.ack seq=${data.optLong("seq")}")
                    control.receive(data)
                }
            }
            "mobile" -> mobile.receive(origin, data)
        }
    }

    private fun send(port: WebExtension.Port, channel: String, message: JSONObject) {
        port.postMessage(JSONObject().put("channel", channel).put("data", message.toString()))
        if (message.has("capabilities")) trace("1flowbase.mobile.v1 capabilities=${message.getJSONArray("capabilities")}")
        if (message.optString("type") == "host.snapshot") trace("host.snapshot seq=${message.getLong("seq")}")
    }

    override fun onDisconnect(port: WebExtension.Port) {
        if (port === active) reset()
    }

    private fun reset() {
        active = null
        control.close()
        mobile.close()
    }

    fun closeDocument() {
        val previous = active
        reset()
        previous?.disconnect()
    }

    fun close() {
        extension?.let { session.webExtensionController.setMessageDelegate(it, null, "flowbase_host") }
        extension = null
        closeDocument()
    }
}
