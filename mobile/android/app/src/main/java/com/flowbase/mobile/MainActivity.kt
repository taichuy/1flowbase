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
    private val state = HostState()
    private val backDispatcher = HostBackDispatcher(::trace, ::nativeBack)
    private val control = HostControlBridge(state, backDispatcher)
    private lateinit var network: HostNetworkMonitor
    private var committed: String? = null
    private var recovering = false
    private var pendingRecovery = false
    private val debug get() = applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    private fun trace(message: String) { if (debug) android.util.Log.i("FlowHost", message) }

    private val site get() = prefs.getString("site", null)?.let(::server)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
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
        network = HostNetworkMonitor(getSystemService(android.net.ConnectivityManager::class.java), state) {
            trace("network ${state.networkSeq}")
            if (state.running) control.snapshot()
        }
        network.start()
        if (debug) WebView.setWebContentsDebuggingEnabled(true)
        site?.let { open(it) } ?: configure()
    }

    private fun configure() {
        if (form != null) return
        val current = site
        val page = connectPage(current) { next ->
            if (next == current) dismissForm()
            else if (current == null) save(next)
            else AlertDialog.Builder(this).setTitle("切换服务端？")
                .setMessage("将清理当前登录会话和网页存储，连接到 $next。")
                .setNegativeButton("取消", null).setPositiveButton("切换") { _, _ ->
                    pendingRecovery = false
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
        state.settingsVisible = true
        backDispatcher.cancel()
        if (state.foreground) { control.snapshot(); browser?.onPause() }
        if (!failed) browser?.visibility = View.INVISIBLE
    }

    private fun dismissForm() {
        root.removeView(form); form = null
        if (!failed) browser?.visibility = View.VISIBLE
        state.settingsVisible = false
        if (state.foreground) resumeBrowser()
    }

    private fun save(next: String) {
        prefs.edit().putString("site", next).apply()
        form = null
        committed = null
        recovering = false
        state.settingsVisible = false
        open(next)
    }

    private fun open(origin: String, target: String = origin) {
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
            addView(button("无法打开工作空间，点此重试") { recovering = false; web.loadUrl(target) })
            addView(button("服务端设置") { configure() })
        }
        column.addView(error, LinearLayout.LayoutParams(-1, 0, 1f))
        fun showFailure(value: Boolean) {
            failed = value
            error.visibility = if (value) View.VISIBLE else View.GONE
            web.visibility = if (value) View.GONE else if (form != null) View.INVISIBLE else View.VISIBLE
            if (value) closeDocument()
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
                closeDocument()
                showFailure(!sameSite(origin, url))
                if (failed) view.stopLoading()
            }
            override fun onPageFinished(view: WebView, url: String) {
                if (browser !== view || failed || !sameSite(origin, url) || !sameSite(origin, view.url)) return
                bridge.attach(view, origin)
                control.attach(view, origin, document)
                trace("finished document=$document")
            }
            override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                if (browser === view && !failed && sameSite(origin, url)) committed = url
            }
            override fun onPageCommitVisible(view: WebView, url: String) {
                if (browser !== view || failed || !sameSite(origin, url)) return
                committed = url
                if (recovering) {
                    // A commit followed by an immediate crash is still the same recovery cycle.
                    val generation = document
                    view.postDelayed({ if (browser === view && document == generation) recovering = false }, RECOVERY_STABLE_MS)
                }
            }
            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                if (view !== browser) return true
                trace("renderer gone crash=${detail.didCrash()} recovering=$recovering")
                dispose()
                pendingRecovery = true
                if (state.running) root.post { if (pendingRecovery && state.running) resumeBrowser() }
                return true
            }
            override fun onReceivedError(view: WebView, req: WebResourceRequest, error: WebResourceError) {
                // HTTP response documents (including 401/403/404) belong to the site.
                // Leave SSL handling at WebView's default cancel; never bypass certificate errors.
                if (browser === view && req.isForMainFrame && sameSite(origin, req.url.toString()) &&
                    error.errorCode in transportErrors) showFailure(true)
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, value: Int) {
                if (view !== browser) return
                progress.progress = value
                progress.visibility = if (value == 100) View.INVISIBLE else View.VISIBLE
            }
            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                if (pickingDocument != -1 || browser !== view || !sameSite(origin, view.url) || form != null) return false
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
        web.loadUrl(target)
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
                pickingDocument = -1
            }
        }
    }

    @Deprecated("Legacy Android back dispatch")
    override fun onBackPressed() = back()

    private fun back() {
        if (form != null || browser == null || failed) nativeBack() else control.requestBack()
    }

    private fun nativeBack() {
        val web = browser
        when {
            form != null && site != null -> dismissForm()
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
    private fun resumeBrowser() {
        if (pendingRecovery) {
            if (isFinishing || isDestroyed) return
            pendingRecovery = false
            val origin = site ?: return configure()
            val target = committed?.takeIf { sameSite(origin, it) } ?: origin
            if (recovering) {
                root.removeAllViews()
                root.addView(LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(button("页面意外退出，点此重试") { recovering = false; open(origin, target) })
                    addView(button("服务端设置") { configure() })
                })
                return
            }
            recovering = true
            trace("rebuild sameSite=${sameSite(origin, target)}")
            open(origin, target)
        }
        browser?.onResume()
        control.snapshot()
    }
    override fun onStart() {
        super.onStart()
        state.foreground = true
        state.resumeSeq++
        trace("start ${state.resumeSeq}")
        if (form == null) resumeBrowser()
    }
    override fun onPause() {
        CookieManager.getInstance().flush()
        super.onPause()
    }
    override fun onStop() {
        state.foreground = false
        backDispatcher.cancel()
        if (form == null) { control.snapshot(); browser?.onPause() }
        trace("stop")
        super.onStop()
    }
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        val previous = state.pressureSeq
        state.trim(level)
        trace("trim=$level pressure=${state.pressure} running=${state.running}")
        if (state.running && state.pressureSeq != previous) control.snapshot()
    }
    override fun onLowMemory() {
        super.onLowMemory()
        onTrimMemory(TRIM_MEMORY_RUNNING_CRITICAL)
    }
    private fun closeDocument() {
        document++
        control.close()
        bridge.close()
        pick?.onReceiveValue(null)
        pick = null
    }
    private fun dispose() {
        val old = browser ?: return
        browser = null
        closeDocument()
        (old.parent as? android.view.ViewGroup)?.removeView(old)
        old.destroy()
    }
    override fun onDestroy() {
        pendingRecovery = false
        network.close()
        dispose()
        super.onDestroy()
    }
    companion object {
        private const val FILE = 12
        private const val RECOVERY_STABLE_MS = 5000L
        private val transportErrors = setOf(WebViewClient.ERROR_HOST_LOOKUP, WebViewClient.ERROR_CONNECT,
            WebViewClient.ERROR_TIMEOUT, WebViewClient.ERROR_IO, WebViewClient.ERROR_FAILED_SSL_HANDSHAKE)
    }
}
