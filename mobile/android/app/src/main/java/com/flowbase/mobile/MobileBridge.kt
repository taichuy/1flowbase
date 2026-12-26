package com.flowbase.mobile

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.provider.MediaStore
import android.util.Base64
import android.webkit.WebMessage
import android.webkit.WebMessagePort
import android.webkit.WebView
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/** One transferable port per top-level document. Never inject a Java object into frames. */
class MobileBridge(private val host: Activity, private val settings: () -> Unit) {
    private var port: WebMessagePort? = null
    private var prompt: AlertDialog? = null
    private var pendingPhoto: ((String?, String?) -> Unit)? = null
    private val camera get() = Intent(MediaStore.ACTION_IMAGE_CAPTURE)

    fun close() {
        runCatching { port?.close() }
        port = null
        prompt?.dismiss()
        prompt = null
        // Reserve the activity result slot without retaining a dead WebView callback.
        if (pendingPhoto != null) pendingPhoto = { _, _ -> }
    }

    fun attach(web: WebView, site: String) {
        if (port != null || !sameSite(site, web.url)) return
        val (local, remote) = web.createWebMessageChannel()
        port = local
        val available = mutableListOf("share", "settings.open")
        if (camera.resolveActivity(host.packageManager) != null) available.add("camera.capture")
        fun active() = port === local && sameSite(site, web.url)
        local.setWebMessageCallback(object : WebMessagePort.WebMessageCallback() {
            override fun onMessage(channel: WebMessagePort, message: WebMessage) {
                if (!active()) return
                val request = runCatching { JSONObject(message.data ?: return) }.getOrNull() ?: return
                val id = request.opt("id") as? String ?: return
                val method = request.optString("method")
                fun reply(value: Any?, error: String? = null) {
                    if (active()) local.postMessage(WebMessage(JSONObject().put("id", id)
                        .put("result", value).put("error", error).toString()))
                }
                if (method !in available) return reply(null, "unsupported")
                if (!host.hasWindowFocus() || prompt != null || pendingPhoto != null) return reply(null, "busy")
                val text = request.optJSONObject("params")?.opt("text") as? String
                val action = when (method) {
                    "camera.capture" -> "拍照并将预览图交给此站点"
                    "settings.open" -> "打开服务端设置"
                    else -> if (text.isNullOrBlank()) return reply(null, "invalid") else "打开系统分享\n\n$text"
                }
                prompt = AlertDialog.Builder(host).setTitle(site).setMessage(action)
                    .setNegativeButton("取消") { _, _ -> reply(null, "cancelled") }
                    .setOnCancelListener { reply(null, "cancelled") }
                    .setPositiveButton("继续") { _, _ ->
                        if (!active()) return@setPositiveButton
                        try {
                            when (method) {
                                "camera.capture" -> {
                                    pendingPhoto = { photo, error -> reply(photo, error) }
                                    host.startActivityForResult(camera, PHOTO)
                                }
                                "settings.open" -> { reply(true); settings() }
                                else -> { share(text!!); reply(true) }
                            }
                        } catch (_: RuntimeException) {
                            pendingPhoto = null
                            reply(null, "unavailable")
                        }
                    }.setOnDismissListener { prompt = null }.show()
            }
        })
        web.postWebMessage(WebMessage("1flowbase.mobile.v1", arrayOf(remote)), Uri.parse(site))
        local.postMessage(WebMessage(JSONObject().put("capabilities", JSONArray(available)).toString()))
    }

    fun share(text: String) {
        val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        host.startActivity(Intent.createChooser(intent, "分享"))
    }

    fun onPhoto(data: Intent?) {
        val finish = pendingPhoto ?: return
        pendingPhoto = null
        @Suppress("DEPRECATION")
        val bitmap = data?.getParcelableExtra<Bitmap>("data") ?: return finish(null, "cancelled")
        val bytes = ByteArrayOutputStream()
        if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 90, bytes)) return finish(null, "encoding")
        finish("data:image/jpeg;base64," + Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP), null)
    }

    companion object { const val PHOTO = 11 }
}
