package com.flowbase.mobile

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.widget.*
import org.json.JSONObject
import java.net.URL
import java.net.HttpURLConnection

internal val green = Color.rgb(0, 124, 84)
internal val ink = Color.rgb(21, 43, 39)
internal val muted = Color.rgb(80, 103, 99)
internal fun Activity.dp(n: Int) = (n * resources.displayMetrics.density).toInt()
internal fun Activity.label(copy: String, size: Int, tint: Int = ink) = TextView(this).apply {
    text = copy; textSize = size.toFloat(); setTextColor(tint); gravity = Gravity.CENTER_VERTICAL
}
internal fun Activity.button(copy: String, run: () -> Unit) = Button(this, null, android.R.attr.borderlessButtonStyle).apply {
    text = copy; textSize = 15f; isAllCaps = false; setTextColor(green); minWidth = 0
    setOnClickListener { run() }
}

private fun reachable(site: String): Boolean {
    val conn = URL("$site/api/public/auth/login-entries").openConnection() as HttpURLConnection
    return try {
        conn.instanceFollowRedirects = false
        conn.connectTimeout = 8000
        conn.readTimeout = 8000
        conn.useCaches = false
        if (conn.responseCode != 200) return false
        val payload = JSONObject(conn.inputStream.bufferedReader().use { it.readText() })
        payload.optJSONObject("data")?.optJSONArray("login_entries") != null
    } finally { conn.disconnect() }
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
            addView(button("‹ 返回") { save(current) })
            addView(label("服务端设置", 17).apply {
                gravity = Gravity.CENTER; setTypeface(null, Typeface.BOLD)
            }, LinearLayout.LayoutParams(0, -1, 1f))
            addView(button("关闭 ×") { save(current) })
        }, height = 48)
        row(label("当前服务器", 14, muted), 24)
        row(label(current, 16).apply { setTypeface(null, Typeface.BOLD) }, 8)
    } else {
        row(label("1flowbase", 21).apply {
            setTypeface(null, Typeface.BOLD); compoundDrawablePadding = dp(9)
            val logo = applicationInfo.loadIcon(packageManager).apply { setBounds(0, 0, dp(36), dp(36)) }
            setCompoundDrawables(logo, null, null, null)
        })
        row(label("连接工作空间", 28).apply { setTypeface(null, Typeface.BOLD) }, 50)
        row(label("输入你信任的 1flowbase 网站地址，连接后在网页中登录。", 15, muted), 10)
    }
    row(label("服务端地址", 14), 32)
    val input = EditText(this).apply {
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        setSingleLine(); setText(current.orEmpty()); hint = "https://flow.example.com"; textSize = 16f
        setPadding(dp(12), 0, dp(12), 0)
        background = GradientDrawable().apply { cornerRadius = dp(10).toFloat(); setStroke(dp(1), Color.LTGRAY); setColor(Color.WHITE) }
    }
    row(input, 8, 54)
    row(label("支持 HTTP 和 HTTPS，省略协议时使用 HTTPS。HTTP 明文传输，请仅在可信网络使用。", 13, muted), 8)
    val status = label("", 13, muted)
    row(status, 8)

    fun connect(commit: Boolean) {
        if (!input.isEnabled) return
        val site = server(input.text.toString()) ?: run { input.error = "请输入完整的 HTTP 或 HTTPS 服务端地址"; return }
        input.isEnabled = false
        status.text = "正在验证服务端…"; status.setTextColor(muted)
        Thread {
            val ok = runCatching { reachable(site) }.getOrDefault(false)
            runOnUiThread {
                if (!input.isAttachedToWindow || isFinishing) return@runOnUiThread
                input.isEnabled = true
                status.setTextColor(if (ok) green else Color.rgb(177, 50, 37))
                status.text = if (ok) "已连接 · $site" else "连接失败，请检查网络、证书和服务端地址。"
                if (ok && commit) save(site)
            }
        }.start()
    }
    row(button("保存并进入") { connect(true) }.apply {
        setTextColor(Color.WHITE)
        background = GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(green) }
    }, 28, 52)
    row(button("测试连接") { connect(false) }, 6)
    if (current != null) row(label("切换服务器会清除当前会话，需要重新登录。", 13, muted), 12)
    return ScrollView(this).apply { addView(content) }
}
