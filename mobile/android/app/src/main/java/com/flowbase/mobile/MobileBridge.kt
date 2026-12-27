package com.flowbase.mobile

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Bitmap
import android.provider.MediaStore
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/** One transferable port per top-level document. Never inject a Java object into frames. */
class MobileBridge(private val host: Activity, private val settings: () -> Unit) {
    private var post: ((JSONObject) -> Unit)? = null
    private val available by lazy {
        buildList {
            add("share")
            add("settings.open")
            if (camera.resolveActivity(host.packageManager) != null) add("camera.capture")
        }
    }
    private var prompt: AlertDialog? = null
    private var pendingPhoto: ((String?, String?) -> Unit)? = null
    private val camera get() = Intent(MediaStore.ACTION_IMAGE_CAPTURE)

    fun close() {
        post = null
        prompt?.dismiss()
        prompt = null
        // Reserve the activity result slot without retaining a previous document.
        if (pendingPhoto != null) pendingPhoto = { _, _ -> }
    }

    fun attach(send: (JSONObject) -> Unit) {
        post = send
        send(JSONObject().put("capabilities", JSONArray(available)))
    }

    fun receive(site: String, request: JSONObject) {
        val deliver = post ?: return
        val id = request.opt("id") as? String ?: return
        val method = request.optString("method")
        fun reply(value: Any?, error: String? = null) {
            if (post === deliver) deliver(JSONObject().put("id", id)
                .put("result", value).put("error", error))
        }
        if (method !in available) return reply(null, "unsupported")
        if (!host.hasWindowFocus() || prompt != null || pendingPhoto != null) return reply(null, "busy")
        val text = request.optJSONObject("params")?.opt("text") as? String ?: ""
        val action = when (method) {
            "camera.capture" -> host.getString(R.string.camera_prompt)
            "settings.open" -> host.getString(R.string.settings_prompt)
            else -> if (text.isBlank()) return reply(null, "invalid") else host.getString(R.string.share_prompt, text)
        }
        prompt = AlertDialog.Builder(host).setTitle(site).setMessage(action)
            .setNegativeButton(host.getString(R.string.cancel)) { _, _ -> reply(null, "cancelled") }
            .setOnCancelListener { reply(null, "cancelled") }
            .setPositiveButton(host.getString(R.string.continue_action)) { _, _ ->
                if (post !== deliver) return@setPositiveButton
                try {
                    when (method) {
                        "camera.capture" -> {
                            pendingPhoto = { photo, error -> reply(photo, error) }
                            host.startActivityForResult(camera, PHOTO)
                        }
                        "settings.open" -> { reply(true); settings() }
                        else -> { share(text); reply(true) }
                    }
                } catch (_: RuntimeException) {
                    pendingPhoto = null
                    reply(null, "unavailable")
                }
            }.setOnDismissListener { prompt = null }.show()
    }

    fun share(text: String) {
        val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        host.startActivity(Intent.createChooser(intent, host.getString(R.string.share)))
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
