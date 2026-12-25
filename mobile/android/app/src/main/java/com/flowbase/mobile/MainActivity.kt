@file:Suppress("DEPRECATION")
package com.flowbase.mobile

import android.app.Activity
import android.app.AlertDialog
import android.app.DownloadManager
import android.window.OnBackInvokedDispatcher
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.webkit.*
import android.widget.*

class MainActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("connection", MODE_PRIVATE) }
    private val bridge = MobileBridge(this) { configure() }
    private lateinit var root: FrameLayout
    private var browser: WebView? = null
    private var form: View? = null
    private var pick: ValueCallback<Array<Uri>>? = null
    private var document = 0
    private var pickingDocument = -1
    private var failed = false
    private val site get() = prefs.getString("site", null)?.let(::server)

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        root = FrameLayout(this).apply { setBackgroundColor(Color.WHITE) }
        setContentView(root)
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
            root.setOnApplyWindowInsetsListener { view, insets ->
                val safe = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime() or WindowInsets.Type.displayCutout())
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                WindowInsets.CONSUMED
            }
        }
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { back() }
        }
        site?.let(::open) ?: configure()
    }

    private fun configure() {
        if (form != null) return
        val current = site
        val page = connectPage(current) { next ->
            if (next == current && browser != null) dismissForm()
            else if (current == null) save(next)
            else AlertDialog.Builder(this).setTitle("切换服务端？")
                .setMessage("将清理当前登录会话和网页存储，连接到 $next。")
                .setNegativeButton("取消", null).setPositiveButton("切换") { _, _ ->
                    browser?.clearCache(true)
                    dispose()
                    root.removeAllViews()
                    root.addView(ProgressBar(this))
                    WebStorage.getInstance().deleteAllData()
                    CookieManager.getInstance().removeAllCookies {
                        CookieManager.getInstance().flush()
                        if (!isDestroyed && !isFinishing) save(next)
                    }
                }.show()
        }
        form = page
        page.setBackgroundColor(Color.WHITE)
        root.addView(page)
        browser?.onPause()
        browser?.visibility = View.INVISIBLE
    }

    private fun dismissForm() {
        root.removeView(form); form = null
        if (!failed) browser?.visibility = View.VISIBLE
        browser?.onResume()
    }

    private fun save(next: String) {
        prefs.edit().putString("site", next).apply()
        form = null
        open(next)
    }

    private fun open(origin: String) {
        root.removeAllViews()
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(column)
        val web = WebView(this)
        browser = web
        val progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal)
        root.addView(progress, -1, dp(2))
        column.addView(web, LinearLayout.LayoutParams(-1, 0, 1f))
        val error = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = android.view.Gravity.CENTER
            addView(button("无法打开工作空间，点此重试") { web.loadUrl(origin) })
            addView(button("服务端设置") { configure() })
        }
        column.addView(error, LinearLayout.LayoutParams(-1, 0, 1f))
        fun showFailure(value: Boolean) {
            failed = value
            error.visibility = if (value) View.VISIBLE else View.GONE
            web.visibility = if (value) View.GONE else if (form != null) View.INVISIBLE else View.VISIBLE
            if (value) bridge.close()
        }
        showFailure(false)
        web.settings.apply {
            // Presentation hint only. Native capabilities still require a scoped port.
            userAgentString = "$userAgentString FlowbaseAndroid/2"
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false)
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                if (!request.isForMainFrame) return false
                val uri = request.url
                if (sameSite(origin, uri.toString())) return false
                if (request.hasGesture() && uri.scheme in listOf("https", "http", "mailto", "tel")) {
                    runCatching { startActivity(Intent(Intent.ACTION_VIEW, uri)) }
                }
                return true
            }
            override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                if (browser !== view) return
                document++; bridge.close()
                showFailure(!sameSite(origin, url))
                if (failed) view.stopLoading()
            }
            override fun onPageFinished(view: WebView, url: String) {
                if (browser === view && !failed && sameSite(origin, url)) bridge.attach(view, origin)
            }
            override fun onReceivedError(view: WebView, req: WebResourceRequest, error: WebResourceError) {
                if (browser === view && req.isForMainFrame) showFailure(true)
            }
            override fun onReceivedHttpError(view: WebView, req: WebResourceRequest, response: WebResourceResponse) {
                if (browser === view && req.isForMainFrame) showFailure(true)
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, value: Int) {
                progress.progress = value
                progress.visibility = if (value == 100) View.INVISIBLE else View.VISIBLE
            }
            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                if (pick != null || browser !== view || !sameSite(origin, view.url) || form != null) return false
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(params.acceptTypes.singleOrNull()?.takeIf { '/' in it } ?: "*/*")
                    .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.mode == FileChooserParams.MODE_OPEN_MULTIPLE)
                return runCatching {
                    startActivityForResult(intent, FILE)
                    pick = callback; pickingDocument = document; true
                }.getOrDefault(false)
            }
        }
        web.setDownloadListener { url, _, _, _, _ ->
            if (!sameSite(origin, url)) return@setDownloadListener
            AlertDialog.Builder(this).setTitle("下载文件？").setMessage(Uri.parse(url).path)
                .setNegativeButton("取消", null).setPositiveButton("下载") { _, _ ->
                    val request = DownloadManager.Request(Uri.parse(url))
                        .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                        .setDestinationInExternalPublicDir(android.os.Environment.DIRECTORY_DOWNLOADS, "flowbase-${System.currentTimeMillis()}")
                    runCatching { getSystemService(DownloadManager::class.java).enqueue(request) }
                        .onFailure { Toast.makeText(this, "无法启动下载", Toast.LENGTH_SHORT).show() }
                }.show()
        }
        web.loadUrl(origin)
    }

    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        val response = data?.takeIf { result == RESULT_OK }
        when (code) {
            MobileBridge.PHOTO -> bridge.onPhoto(response)
            FILE -> {
                val files = response?.clipData?.let { clip ->
                    (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }.toTypedArray()
                } ?: response?.data?.let { arrayOf(it) }
                pick?.onReceiveValue(files?.takeIf { document == pickingDocument && it.all { uri -> uri.scheme == "content" } })
                pick = null
            }
        }
    }

    @Deprecated("Legacy Android back dispatch")
    override fun onBackPressed() = back()

    private fun back() {
        val web = browser
        when {
            form != null && web != null -> dismissForm()
            web != null && web.canGoBack() -> web.goBack()
            web != null -> {
                // Also reachable on the sign-in screen and on older Web deployments.
                val link = web.url?.takeIf { sameSite(site ?: "", it) }?.let {
                    Uri.parse(it).buildUpon().clearQuery().fragment(null).build().toString()
                }
                val actions = linkedMapOf<String, () -> Unit>(
                    "刷新" to { if (failed) site?.let { web.loadUrl(it) } else web.reload() },
                    "服务端设置" to { configure() }
                )
                if (!failed && link != null) actions["分享"] = { bridge.share(link) }
                actions["退出应用"] = { finish() }
                AlertDialog.Builder(this).setItems(actions.keys.toTypedArray()) { _, index ->
                    actions.values.elementAt(index)()
                }.show()
            }
            else -> finish()
        }
    }
    override fun onPause() {
        browser?.onPause(); CookieManager.getInstance().flush(); super.onPause()
    }
    override fun onResume() {
        super.onResume(); if (form == null) browser?.onResume()
    }
    private fun dispose() {
        bridge.close(); pick?.onReceiveValue(null); pick = null
        val old = browser ?: return
        browser = null
        (old.parent as? android.view.ViewGroup)?.removeView(old)
        old.destroy()
    }
    override fun onDestroy() { dispose(); super.onDestroy() }
    companion object { private const val FILE = 12 }
}
