package com.flowbase.mobile

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.widget.*
import org.json.JSONException
import org.json.JSONObject
import org.json.JSONTokener
import java.io.IOException
import java.net.URL
import java.net.HttpURLConnection

internal val green get() = Color.rgb(0, 124, 84)
internal val ink get() = Color.rgb(21, 43, 39)
internal val muted get() = Color.rgb(80, 103, 99)
internal fun Activity.dp(n: Int) = (n * resources.displayMetrics.density).toInt()
internal fun Activity.label(copy: String, size: Int, tint: Int = ink) = TextView(this).apply {
    text = copy; textSize = size.toFloat(); setTextColor(tint); gravity = Gravity.CENTER_VERTICAL
}
internal fun Activity.button(copy: String, run: () -> Unit) = Button(this, null, android.R.attr.borderlessButtonStyle).apply {
    text = copy; textSize = 15f; isAllCaps = false; setTextColor(green); minWidth = 0
    setOnClickListener { run() }
}

internal fun Activity.primaryButton(copy: String, run: () -> Unit) = button(copy, run).apply {
    setTextColor(Color.WHITE)
    background = GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(green) }
}

internal enum class ProbeStatus { REACHABLE, NETWORK_ERROR, SERVER_ERROR, INVALID_SERVER }

internal fun classifyProbeResponse(responseCode: Int, body: String?): ProbeStatus {
    if (responseCode in 500..599) return ProbeStatus.SERVER_ERROR
    if (responseCode != 200 || body == null) return ProbeStatus.INVALID_SERVER
    return try {
        val json = JSONTokener(body)
        val entries = JSONObject(json).optJSONObject("data")?.optJSONArray("login_entries")
        if (entries != null && json.nextClean() == '\u0000') ProbeStatus.REACHABLE else ProbeStatus.INVALID_SERVER
    } catch (_: JSONException) {
        ProbeStatus.INVALID_SERVER
    }
}

internal fun probeServer(site: String): ProbeStatus {
    val conn = URL("$site/api/public/auth/login-entries").openConnection() as HttpURLConnection
    return try {
        conn.instanceFollowRedirects = false
        conn.connectTimeout = 8000
        conn.readTimeout = 8000
        conn.useCaches = false
        val code = conn.responseCode
        val body = if (code == 200) conn.inputStream.bufferedReader().use { it.readText() } else null
        classifyProbeResponse(code, body)
    } catch (_: IOException) {
        ProbeStatus.NETWORK_ERROR
    } finally { conn.disconnect() }
}

internal fun ProbeStatus.failureMessage() = when (this) {
    ProbeStatus.NETWORK_ERROR -> R.string.connection_failed
    ProbeStatus.SERVER_ERROR -> R.string.server_unavailable
    ProbeStatus.INVALID_SERVER -> R.string.invalid_server
    ProbeStatus.REACHABLE -> error("Successful probe has no failure message")
}

internal fun Activity.connectPage(current: String?, save: (String) -> Unit): View {
    val content = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(if (current == null) 42 else 8), dp(20), dp(24))
    }
    fun row(child: View, top: Int = 0, height: Int = -2) {
        content.addView(child, LinearLayout.LayoutParams(-1, if (height > 0) dp(height) else height).apply { topMargin = dp(top) })
    }
    if (current != null) {
        row(LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(button(getString(R.string.nav_back)) { save(current) })
            addView(label(getString(R.string.server_settings), 17).apply {
                gravity = Gravity.CENTER; setTypeface(null, Typeface.BOLD)
            }, LinearLayout.LayoutParams(0, -1, 1f))
            addView(button(getString(R.string.nav_close)) { save(current) })
        }, height = 48)
        row(label(getString(R.string.current_server), 14, muted), 24)
        row(label(current, 16).apply { setTypeface(null, Typeface.BOLD) }, 8)
    } else {
        row(label("1flowbase", 21).apply {
            setTypeface(null, Typeface.BOLD); compoundDrawablePadding = dp(9)
            val logo = applicationInfo.loadIcon(packageManager).apply { setBounds(0, 0, dp(36), dp(36)) }
            setCompoundDrawables(logo, null, null, null)
        })
        row(label(getString(R.string.connect_workspace), 28).apply { setTypeface(null, Typeface.BOLD) }, 50)
        row(label(getString(R.string.connect_instructions), 15, muted), 10)
    }
    row(label(getString(R.string.server_address), 14), 32)
    val input = EditText(this).apply {
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        setSingleLine(); setText(current.orEmpty()); hint = "https://flow.example.com"; textSize = 16f
        setPadding(dp(12), 0, dp(12), 0)
        background = GradientDrawable().apply { cornerRadius = dp(10).toFloat(); setStroke(dp(1), Color.LTGRAY); setColor(Color.WHITE) }
    }
    row(input, 8, 54)
    row(label(getString(R.string.server_protocol_hint), 13, muted), 8)
    val status = label("", 13, muted)
    row(status, 8)

    fun connect(commit: Boolean) {
        if (!input.isEnabled) return
        val site = server(input.text.toString()) ?: run {
            input.error = getString(R.string.invalid_server_address)
            return
        }
        input.isEnabled = false
        status.text = getString(R.string.checking_server); status.setTextColor(muted)
        Thread {
            val result = probeServer(site)
            val ok = result == ProbeStatus.REACHABLE
            runOnUiThread {
                if (!input.isAttachedToWindow || isFinishing) return@runOnUiThread
                input.isEnabled = true
                status.setTextColor(if (ok) green else Color.rgb(177, 50, 37))
                status.text = if (ok) getString(R.string.connected_to_server, site)
                    else getString(result.failureMessage())
                if (ok && commit) save(site)
            }
        }.start()
    }
    row(primaryButton(getString(R.string.save_and_open)) { connect(true) }, 28, 52)
    row(button(getString(R.string.test_connection)) { connect(false) }, 6)
    if (current != null) row(label(getString(R.string.switch_server_hint), 13, muted), 12)
    return ScrollView(this).apply { addView(content) }
}
