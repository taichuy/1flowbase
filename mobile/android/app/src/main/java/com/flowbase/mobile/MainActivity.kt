@file:Suppress("DEPRECATION")
package com.flowbase.mobile

import android.app.Activity
import android.app.AlertDialog
import android.app.DownloadManager
import android.window.OnBackInvokedDispatcher
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import org.mozilla.geckoview.*
import org.mozilla.geckoview.GeckoSession.NavigationDelegate
import android.widget.*

class MainActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("connection", MODE_PRIVATE) }
    private val bridge = MobileBridge(this) { configure() }
    private lateinit var root: FrameLayout
    private var browser: GeckoView? = null
    private var session: GeckoSession? = null
    private var transport: GeckoBridgePort? = null
    private val prompts = GeckoPromptDelegate(this)
    private val runtime get() = sharedRuntime ?: GeckoRuntime.create(applicationContext,
        GeckoRuntimeSettings.Builder().remoteDebuggingEnabled(debug).consoleOutput(debug).build()
    ).also { sharedRuntime = it }
    private var form: View? = null
    private var switching = false
    private var canGoBack = false
    private var failed = false
    private lateinit var lastRetryUrl: String
    private val state = HostState()
    private val backDispatcher = HostBackDispatcher(::trace, ::nativeBack)
    private val control = HostControlBridge(state, backDispatcher)
    private lateinit var network: HostNetworkMonitor
    private var committed: String? = null
    private var recovering = false
    private var pendingRecovery = false
    private val debug by lazy { applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0 }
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
            if (state.online == true && failed && state.running && !switching) {
                site?.let { reconnect(it) }
            } else if (state.running) control.snapshot()
        }
        network.start()
        site?.let { open(it) } ?: configure()
    }

    private fun configure() {
        if (form != null) return
        val current = site
        val page = connectPage(current) { next ->
            if (next == current) dismissForm()
            else if (current == null) save(next)
            else AlertDialog.Builder(this).setTitle(getString(R.string.switch_server_title))
                .setMessage(getString(R.string.switch_server_message, next))
                .setNegativeButton(getString(R.string.cancel), null).setPositiveButton(getString(R.string.switch_server_action)) { _, _ ->
                    switchSite(current, next)
                }.show()
        }
        form = page
        page.setBackgroundColor(Color.WHITE)
        root.addView(page)
        state.settingsVisible = true
        backDispatcher.cancel()
        if (state.foreground) { control.snapshot(); session?.setActive(false) }
        if (!failed) browser?.visibility = View.INVISIBLE
    }

    private fun switchSite(current: String, next: String) {
        switching = true
        pendingRecovery = false
        dispose()
        root.removeAllViews()
        root.addView(ProgressBar(this))
        fun finishSwitch(success: Boolean) {
            if (isDestroyed || isFinishing) return
            switching = false
            save(if (success) next else current)
            if (!success) {
                configure()
                Toast.makeText(this, getString(R.string.clear_site_data_failed), Toast.LENGTH_SHORT).show()
            }
        }
        runtime.storageController.clearData(StorageController.ClearFlags.ALL)
            .accept({ finishSwitch(true) }, { finishSwitch(false) })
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

    private fun reconnect(origin: String) {
        if (!failed) return
        dispose()
        recovering = false
        open(origin, lastRetryUrl)
    }

    private fun open(origin: String, target: String = origin) {
        lastRetryUrl = target
        var probeFailure: ProbeStatus? = null
        root.removeAllViews()
        val web = GeckoView(this)
        browser = web
        val ua = "${GeckoSession.getDefaultUserAgent()} FlowbaseAndroid/2"
        val page = GeckoSession(GeckoSessionSettings.Builder().userAgentOverride(ua).build())
        session = page
        canGoBack = false
        val port = GeckoBridgePort(page, origin, control, bridge, ::trace)
        transport = port
        val progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal)
        root.addView(progress, -1, dp(2))
        root.addView(web, 0)
        val reason = label(getString(R.string.connection_failed), 15, muted).apply {
            gravity = Gravity.CENTER
            setPadding(0, dp(12), 0, dp(28))
        }
        val errorView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(28), dp(24), dp(28), dp(24))
            addView(label(getString(R.string.workspace_open_failed), 24).apply {
                gravity = Gravity.CENTER
                setTypeface(null, android.graphics.Typeface.BOLD)
            })
            addView(reason)
            addView(primaryButton(getString(R.string.reconnect)) { reconnect(origin) }, -1, dp(52))
            addView(button(getString(R.string.server_settings)) { configure() }, -1, dp(52))
        }
        root.addView(errorView)
        fun showFailure(value: Boolean) {
            failed = value
            errorView.visibility = if (value) View.VISIBLE else View.GONE
            web.visibility = if (value) View.GONE else if (form != null) View.INVISIBLE else View.VISIBLE
            if (value) {
                progress.visibility = View.INVISIBLE
                port.closeDocument()
                prompts.close()
            }
        }
        showFailure(false)
        page.promptDelegate = prompts
        page.navigationDelegate = object : NavigationDelegate {
            override fun onLoadRequest(session: GeckoSession, request: NavigationDelegate.LoadRequest): GeckoResult<AllowOrDeny> {
                if (sameSite(origin, request.uri)) {
                    if (request.target != NavigationDelegate.TARGET_WINDOW_NEW) return GeckoResult.allow()
                    page.loadUri(request.uri)
                } else if (request.hasUserGesture && !request.isRedirect && state.running) {
                    val uri = Uri.parse(request.uri)
                    if (uri.scheme in listOf("https", "http", "mailto", "tel")) {
                        runCatching { startActivity(Intent(Intent.ACTION_VIEW, uri)) }
                    }
                }
                return GeckoResult.deny()
            }
            override fun onLocationChange(session: GeckoSession, url: String?,
                perms: List<GeckoSession.PermissionDelegate.ContentPermission>, hasUserGesture: Boolean) {
                if (sameSite(origin, url)) committed = url
            }
            override fun onCanGoBack(session: GeckoSession, value: Boolean) {
                canGoBack = value
            }
            override fun onLoadError(session: GeckoSession, uri: String?, error: WebRequestError): GeckoResult<String>? {
                if (uri != null && sameSite(origin, uri)) {
                    if (probeFailure == null) lastRetryUrl = uri
                    trace("load failed code=${error.code}")
                    showFailure(true)
                }
                return null
            }
        }
        page.progressDelegate = object : GeckoSession.ProgressDelegate {
            override fun onPageStart(session: GeckoSession, url: String) {
                port.closeDocument()
                prompts.close()
                if (probeFailure != null) return
                showFailure(false)
                progress.progress = 0
                progress.visibility = View.VISIBLE
            }
            override fun onProgressChange(session: GeckoSession, value: Int) {
                progress.progress = value
            }
            override fun onPageStop(session: GeckoSession, success: Boolean) {
                progress.visibility = View.INVISIBLE
                if (success && recovering) web.postDelayed({
                    if (page === this@MainActivity.session) recovering = false
                }, RECOVERY_STABLE_MS)
            }
        }
        page.contentDelegate = object : GeckoSession.ContentDelegate {
            override fun onCrash(session: GeckoSession) = rendererGone(session, "crash")
            override fun onKill(session: GeckoSession) = rendererGone(session, "kill")
            override fun onExternalResponse(session: GeckoSession, response: WebResponse) {
                response.body?.close()
                if (state.running && sameSite(origin, response.uri)) {
                    confirmDownload(page, Uri.parse(response.uri))
                }
            }
        }
        page.open(runtime)
        web.setSession(page)
        page.setActive(state.running)
        runtime.webExtensionController.ensureBuiltIn("resource://android/assets/flowbase_bridge/",
            "bridge@mobile.flowbase.com").accept({ extension ->
            if (session === page && extension != null) {
                port.bind(extension)
                trace("GeckoView UA=$ua")
                page.loadUri(target)
                Thread {
                    val status = probeServer(origin)
                    if (status != ProbeStatus.REACHABLE) runOnUiThread {
                        if (session === page && !isFinishing && !isDestroyed) {
                            probeFailure = status
                            page.stop()
                            reason.setText(status.failureMessage())
                            showFailure(true)
                        }
                    }
                }.start()
            }
        }, {
            if (session === page) {
                trace("extension failed ${it?.javaClass?.simpleName}")
                showFailure(true)
            }
        })
    }

    private fun rendererGone(page: GeckoSession, reason: String) {
        if (page !== session) return
        trace("renderer $reason recovering=$recovering")
        dispose()
        pendingRecovery = true
        root.post { if (pendingRecovery && state.running) resumeBrowser() }
    }

    private fun confirmDownload(page: GeckoSession, uri: Uri) {
        AlertDialog.Builder(this).setTitle(getString(R.string.download_title)).setMessage(uri.path)
            .setNegativeButton(getString(R.string.cancel), null).setPositiveButton(getString(R.string.download_action)) { _, _ ->
                if (page !== session) return@setPositiveButton
                val request = DownloadManager.Request(uri)
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                    .setDestinationInExternalPublicDir(android.os.Environment.DIRECTORY_DOWNLOADS, "flowbase-${System.currentTimeMillis()}")
                runCatching { getSystemService(DownloadManager::class.java).enqueue(request) }
                    .onFailure { Toast.makeText(this, getString(R.string.download_start_failed), Toast.LENGTH_SHORT).show() }
            }.show()
    }

    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        val response = data?.takeIf { result == RESULT_OK }
        when (code) {
            MobileBridge.PHOTO -> bridge.onPhoto(response)
            GeckoPromptDelegate.FILE -> prompts.onFileResult(response)
        }
    }

    @Deprecated("Legacy Android back dispatch")
    override fun onBackPressed() = back()

    private fun back() {
        if (switching) return
        if (form != null || failed) nativeBack() else control.requestBack()
    }

    private fun nativeBack() {
        val web = session
        when {
            form != null && site != null -> dismissForm()
            web != null && canGoBack -> web.goBack()
            web != null -> {
                // Also reachable on the sign-in screen and on older Web deployments.
                val link = committed?.let {
                    Uri.parse(it).buildUpon().clearQuery().fragment(null).build().toString()
                }
                val actions = linkedMapOf<String, () -> Unit>(
                    getString(R.string.refresh) to {
                        if (failed) site?.let(::reconnect) else web.reload()
                    },
                    getString(R.string.server_settings) to { configure() }
                )
                if (!failed && link != null) actions[getString(R.string.share)] = { bridge.share(link) }
                actions[getString(R.string.exit_app)] = { finish() }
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
            val target = committed ?: origin
            if (recovering) {
                root.removeAllViews()
                root.addView(LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(button(getString(R.string.page_crash_retry)) { recovering = false; open(origin, target) })
                    addView(button(getString(R.string.server_settings)) { configure() })
                })
                return
            }
            recovering = true
            open(origin, target)
        }
        session?.setActive(true)
        control.snapshot()
    }
    override fun onStart() {
        super.onStart()
        state.foreground = true
        state.resumeSeq++
        trace("start ${state.resumeSeq}")
        if (state.running) resumeBrowser()
    }
    override fun onStop() {
        state.foreground = false
        backDispatcher.cancel()
        if (form == null) { control.snapshot(); session?.setActive(false) }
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
    private fun dispose() {
        val old = session ?: return
        session = null
        old.navigationDelegate = null
        old.progressDelegate = null
        old.contentDelegate = null
        old.promptDelegate = null
        transport?.close()
        transport = null
        prompts.close()
        browser?.releaseSession()
        browser = null
        if (old.isOpen) old.close()
    }
    override fun onDestroy() {
        pendingRecovery = false
        network.close()
        dispose()
        super.onDestroy()
    }
    companion object {
        private var sharedRuntime: GeckoRuntime? = null
        private const val RECOVERY_STABLE_MS = 5000L
    }
}
