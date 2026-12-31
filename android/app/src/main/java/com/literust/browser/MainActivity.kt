package com.literust.browser

import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslError
import android.os.Build
import android.os.Bundle
import android.os.Message
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.ClientCertRequest
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.HttpAuthHandler
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.SafeBrowsingResponse
import android.webkit.SslErrorHandler
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedDispatcher
import java.io.ByteArrayInputStream

/** Native browser chrome. At most one document renderer belongs to the Activity. */
class MainActivity : Activity() {
    private lateinit var store: BrowserStore
    private lateinit var root: LinearLayout
    private lateinit var address: EditText
    private lateinit var status: TextView
    private lateinit var frame: FrameLayout
    private lateinit var home: ScrollView
    private lateinit var homeHeading: TextView
    private lateinit var homeBody: TextView
    private lateinit var restoreNote: TextView
    private lateinit var progress: ProgressBar
    private lateinit var back: Button
    private lateinit var forward: Button
    private lateinit var tabs: Button
    private lateinit var bookmark: Button
    private var web: WebView? = null
    private var committedUrl: String? = null
    private var attemptedUrl: String? = null
    private var failedPage = false
    private var saveWarningShown = false
    private var alive = true

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            isFocusableInTouchMode = true
            isSaveEnabled = false
        }
        setContentView(root)
        window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
            root.setOnApplyWindowInsetsListener { view, insets ->
                val cutouts = WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime()
                val area = insets.getInsets(cutouts)
                view.setPadding(area.left, area.top, area.right, area.bottom)
                insets
            }
            root.requestApplyInsets()
        }
        // Load the exact native library before accepting any input. No alternate
        // address parser or unprotected navigation if this ABI is unavailable.
        try {
            check(NativeNavigation.isSafeWebUrl("https://example.invalid/"))
            store = BrowserStore(this)
        } catch (_: LinkageError) {
            showStartupFailure()
            return
        } catch (_: IllegalStateException) {
            showStartupFailure()
            return
        }
        buildChrome()
        showTab()
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT
            ) { handleSystemBack() }
        }
    }

    private fun showStartupFailure() {
        root.addView(TextView(this).apply {
            text = getString(R.string.core_error)
            gravity = Gravity.CENTER
            setPadding(dp(20), dp(20), dp(20), dp(20))
        }, LinearLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    private fun dp(n: Int) = (resources.displayMetrics.density * n + 0.5f).toInt()

    private fun button(viewId: Int, glyph: String, label: String, action: () -> Unit) =
        Button(this).apply {
            id = viewId
            text = glyph
            textSize = 21f
            contentDescription = label
            isAllCaps = false
            minWidth = 0
            minimumWidth = 0
            minHeight = dp(48)
            setPadding(0, 0, 0, 0)
            isSingleLine = true
            val bg = TypedValue()
            if (theme.resolveAttribute(android.R.attr.selectableItemBackground, bg, true)) {
                setBackgroundResource(bg.resourceId)
            }
            setOnClickListener { action() }
        }

    private fun buildChrome() {
        val inputRow = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
        address = EditText(this).apply {
            id = R.id.address
            setSingleLine()
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_GO or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
                EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            isSaveEnabled = false // A rejected key/draft must not enter activity state.
            if (Build.VERSION.SDK_INT >= 26) importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            hint = getString(R.string.address_hint)
            setSelectAllOnFocus(true)
            setOnEditorActionListener { _, action, event ->
                when {
                    action == EditorInfo.IME_ACTION_GO -> { go(); true }
                    event?.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN -> {
                        go(); true
                    }
                    else -> false
                }
            }
        }
        inputRow.setPadding(dp(8), 0, dp(4), 0)
        inputRow.addView(address, LinearLayout.LayoutParams(0, dp(48), 1f))
        inputRow.addView(button(R.id.go, "→", getString(R.string.go_label)) { go() }, dp(48), dp(48))
        root.addView(inputRow, MATCH_PARENT, WRAP_CONTENT)
        val info = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), 0, dp(8), dp(2))
        }
        status = TextView(this).apply {
            id = R.id.connection_status
            textSize = 12f
            setPadding(0, 0, dp(8), 0)
        }
        info.addView(status, WRAP_CONTENT, WRAP_CONTENT)
        info.addView(TextView(this).apply {
            id = R.id.direct_notice
            text = getString(R.string.direct_notice)
            textSize = 12f
        }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        root.addView(info, MATCH_PARENT, WRAP_CONTENT)
        if (store.recoveryMode || !store.canPersist) {
            root.addView(TextView(this).apply {
                id = R.id.storage_notice
                text = listOfNotNull(
                    getString(R.string.recovery_notice).takeIf { store.recoveryMode },
                    getString(R.string.storage_unavailable).takeUnless { store.canPersist }
                ).joinToString(" ")
                textSize = 13f
                setPadding(dp(12), dp(2), dp(12), dp(2))
                accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            }, MATCH_PARENT, WRAP_CONTENT)
        }
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            visibility = View.INVISIBLE
        }
        root.addView(progress, MATCH_PARENT, dp(3))
        frame = FrameLayout(this)
        root.addView(frame, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        home = ScrollView(this).apply { id = R.id.home; isFillViewport = true }
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(24), dp(16), dp(24), dp(16))
        }
        homeHeading = TextView(this).apply { textSize = 30f; gravity = Gravity.CENTER }
        homeBody = TextView(this).apply { textSize = 16f; gravity = Gravity.CENTER }
        restoreNote = TextView(this).apply {
            textSize = 13f
            gravity = Gravity.CENTER
            setPadding(0, dp(14), 0, 0)
            text = getString(R.string.restore_note)
        }
        body.addView(homeHeading)
        body.addView(homeBody)
        body.addView(restoreNote)
        home.addView(body)
        frame.addView(home)
        val tools = LinearLayout(this)
        back = button(R.id.back, "‹", getString(R.string.back_label)) { step(-1) }
        forward = button(R.id.forward, "›", getString(R.string.forward_label)) { step(1) }
        val reload = button(R.id.reload, "↻", getString(R.string.reload_label)) { reloadPage() }
        tabs = button(R.id.tabs, "1", getString(R.string.tabs_label, 1)) { pickTab() }
        bookmark = button(R.id.bookmark, "☆", getString(R.string.bookmark_add)) { toggleBookmark() }
        val menu = button(R.id.menu, "⋮", getString(R.string.menu_label)) { openMenu() }
        for (view in listOf(back, forward, reload, tabs, bookmark, menu)) {
            tools.addView(view, LinearLayout.LayoutParams(0, dp(48), 1f))
        }
        root.addView(tools, MATCH_PARENT, WRAP_CONTENT)
    }

    private fun go() {
        val target = NativeNavigation.resolve(address.text.toString())
        if (target == null || (target != BLANK && !NativeNavigation.isSafeWebUrl(target))) {
            // Clear rejected input instead of leaving credentials visible or
            // submitting the raw value to a search provider.
            displayAddress(committedUrl)
            toast(R.string.blocked_address)
            return
        }
        hideKeyboard()
        if (target == BLANK) {
            if (store.updateTab(store.activeTab.id, BLANK, "", false)) showTab()
            else toast(R.string.save_error)
        } else {
            navigate(target)
        }
    }

    private fun hideKeyboard() {
        (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
            .hideSoftInputFromWindow(address.windowToken, 0)
        address.clearFocus()
        root.requestFocus()
    }

    private fun displayAddress(url: String?) {
        val value = url?.takeUnless { it == BLANK }.orEmpty()
        if (address.text.toString() != value) address.setText(value)
        if (!address.hasFocus()) address.setSelection(0)
    }

    private fun showTab() {
        retireRenderer()
        val tab = store.activeTab
        committedUrl = null
        attemptedUrl = null
        failedPage = false
        saveWarningShown = false
        showHome()
        displayAddress(null)
        syncControls()
        if (tab.url != BLANK && NativeNavigation.isSafeWebUrl(tab.url)) navigate(tab.url)
    }

    private fun showHome(error: Int? = null) {
        homeHeading.text = getString(if (error == null) R.string.home_title else R.string.page_region)
        homeBody.text = getString(error ?: R.string.home_description)
        restoreNote.visibility = if (error == null) View.VISIBLE else View.GONE
        status.text = if (error == null) getString(R.string.new_tab) else ""
        progress.visibility = View.INVISIBLE
        home.visibility = View.VISIBLE
        web?.visibility = View.INVISIBLE
    }

    private fun navigate(url: String) {
        if (!NativeNavigation.isSafeWebUrl(url)) { toast(R.string.blocked_link); return }
        attemptedUrl = url
        saveWarningShown = false // Explicit navigation may retry persistence.
        val view = web ?: createRenderer() ?: return
        committedUrl = null
        failedPage = false
        displayAddress(url)
        status.setText(R.string.loading)
        home.visibility = View.GONE
        view.visibility = View.VISIBLE
        syncControls()
        view.loadUrl(url)
    }

    @SuppressLint("SetJavaScriptEnabled")
    @Suppress("DEPRECATION")
    private fun createRenderer(): WebView? {
        val tabId = store.activeTab.id
        val view = try { WebView(this) } catch (_: RuntimeException) {
            showHome(R.string.core_error)
            return null
        }
        WebView.setWebContentsDebuggingEnabled(false)
        view.id = R.id.webview
        view.isSaveEnabled = false
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            allowFileAccessFromFileURLs = false
            allowUniversalAccessFromFileURLs = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            javaScriptCanOpenWindowsAutomatically = false
            setSupportMultipleWindows(true) // Reject every requested popup in the chrome client.
            setGeolocationEnabled(false)
            mediaPlaybackRequiresUserGesture = true
            setSupportZoom(true)
            builtInZoomControls = true
            displayZoomControls = false
            useWideViewPort = true
            loadWithOverviewMode = true
            if (Build.VERSION.SDK_INT >= 26) safeBrowsingEnabled = true
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, false)
        val current = { alive && web === view && store.activeTab.id == tabId }
        view.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(v: WebView, request: WebResourceRequest): Boolean {
                val allowed = NativeNavigation.isSafeWebUrl(request.url.toString())
                if (!allowed && request.isForMainFrame && current()) toast(R.string.blocked_link)
                return !current() || !allowed
            }

            override fun shouldInterceptRequest(v: WebView, request: WebResourceRequest): WebResourceResponse? {
                // Runs on a worker thread; never read Activity/WebView state here.
                // No address-bar search or external Intent is permitted for document loads.
                val scheme = request.url.scheme.orEmpty()
                val local = scheme.equals("file", true) || scheme.equals("content", true) ||
                    scheme.equals("android.resource", true)
                return if (local || (request.isForMainFrame && !NativeNavigation.isSafeWebUrl(request.url.toString()))) {
                    WebResourceResponse("text/plain", "UTF-8", 403, "Blocked", emptyMap(),
                        ByteArrayInputStream(byteArrayOf()))
                } else null
            }

            override fun onSafeBrowsingHit(v: WebView, request: WebResourceRequest, threat: Int, response: SafeBrowsingResponse) {
                response.backToSafety(false)
            }

            override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) {
                if (!current()) return
                if (!NativeNavigation.isSafeWebUrl(url)) {
                    // This callback is a second guard for loads not exposed to
                    // shouldOverrideUrlLoading (such as a form transition).
                    v.stopLoading()
                    failedPage = true
                    committedUrl = null
                    showHome(R.string.blocked_link)
                    syncControls()
                    return
                }
                failedPage = false
                committedUrl = null
                attemptedUrl = url
                if (!address.hasFocus()) displayAddress(url)
                status.setText(R.string.loading)
                home.visibility = View.GONE
                v.visibility = View.VISIBLE
                syncControls()
            }

            override fun onPageCommitVisible(v: WebView, url: String) {
                if (!current() || failedPage || url != v.url ||
                    !NativeNavigation.isSafeWebUrl(url)) return
                val first = committedUrl != url
                committedUrl = url
                attemptedUrl = url
                if (!address.hasFocus()) displayAddress(url)
                status.setText(if (Uri.parse(url).scheme.equals("https", true))
                    R.string.https_status else R.string.http_status)
                home.visibility = View.GONE
                v.visibility = View.VISIBLE
                saveCommitted(tabId, url, v.title, first)
                syncControls()
            }

            override fun onPageFinished(v: WebView, url: String) {
                if (!current()) return
                if (!failedPage && committedUrl == url && url == v.url) {
                    saveCommitted(tabId, url, v.title, false)
                }
                syncControls()
            }

            override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (current() && request.isForMainFrame &&
                    request.url.toString() == attemptedUrl) {
                    failedPage = true
                    committedUrl = null
                    showHome(R.string.page_error)
                    syncControls()
                }
            }

            override fun onReceivedSslError(v: WebView, handler: SslErrorHandler, error: SslError) {
                handler.cancel() // Never allow an exception, including on retry.
                if (current() && error.url == attemptedUrl) {
                    failedPage = true
                    committedUrl = null
                    showHome(R.string.ssl_error)
                    syncControls()
                }
            }

            override fun onReceivedHttpAuthRequest(v: WebView, handler: HttpAuthHandler, host: String, realm: String) =
                handler.cancel()

            override fun onReceivedClientCertRequest(v: WebView, request: ClientCertRequest) = request.cancel()

            override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                if (current()) {
                    committedUrl = null
                    failedPage = true
                    retireRenderer(gone = true)
                    showHome(R.string.renderer_error)
                    syncControls()
                }
                return true
            }
        }
        view.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(v: WebView, newProgress: Int) {
                if (!current() || failedPage) return
                progress.progress = newProgress
                progress.visibility = if (newProgress in 1..99) View.VISIBLE else View.INVISIBLE
            }
            override fun onCreateWindow(v: WebView, dialog: Boolean, userGesture: Boolean, msg: Message): Boolean = false
            override fun onPermissionRequest(request: PermissionRequest) = request.deny()
            override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) =
                callback.invoke(origin, false, false)
            override fun onShowFileChooser(
                v: WebView, chooser: ValueCallback<Array<Uri>>, params: FileChooserParams
            ): Boolean {
                chooser.onReceiveValue(null)
                return true
            }
        }
        web = view
        frame.addView(view, 0, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        return view
    }

    private fun saveCommitted(tabId: Long, url: String, title: String?, record: Boolean) {
        // Do not let repeating document/title callbacks retry a refused
        // transaction (including a newer profile from another Activity).
        if (saveWarningShown) return
        val previous = store.activeTab
        if (previous.id != tabId ||
            (!record && previous.url == url && previous.title == title.orEmpty())) return
        if (!store.updateTab(tabId, url, title.orEmpty(), record)) {
            saveWarningShown = true
            toast(R.string.save_error)
        }
    }

    private fun syncControls() {
        val view = web
        back.isEnabled = view?.canGoBack() == true
        forward.isEnabled = view?.canGoForward() == true
        val count = store.tabs.size
        tabs.text = count.toString()
        tabs.contentDescription = getString(R.string.tabs_label, count)
        val url = committedUrl
        val saved = url != null && store.isBookmarked(url)
        bookmark.isEnabled = url != null
        bookmark.text = if (saved) "★" else "☆"
        bookmark.contentDescription = getString(if (saved) R.string.bookmark_remove else R.string.bookmark_add)
    }

    private fun step(offset: Int): Boolean {
        val view = web ?: return false
        val history = view.copyBackForwardList()
        val at = history.currentIndex + offset
        if (at !in 0 until history.size) return false
        val url = history.getItemAtIndex(at)?.url ?: return false
        if (!NativeNavigation.isSafeWebUrl(url)) { toast(R.string.blocked_link); return false }
        hideKeyboard()
        saveWarningShown = false
        view.goBackOrForward(offset)
        return true
    }

    private fun reloadPage() {
        val url = attemptedUrl ?: store.activeTab.url
        if (url == BLANK || !NativeNavigation.isSafeWebUrl(url)) return
        hideKeyboard()
        val view = web
        saveWarningShown = false
        if (view == null || failedPage || view.url != url) navigate(url) else view.reload()
    }

    private fun pickTab() {
        val rows = store.tabs
        val active = store.activeTab.id
        val labels = rows.map { tab ->
            val label = if (tab.url == BLANK) getString(R.string.new_tab) else pageLabel(tab.url, tab.title)
            if (tab.id == active) "✓  $label" else label
        }
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.tabs_label, rows.size))
            .setItems(labels.toTypedArray()) { _, i ->
                val tab = rows[i]
                if (tab.id != active) {
                    if (store.selectTab(tab.id)) { hideKeyboard(); showTab() } else toast(R.string.save_error)
                }
            }
            .setPositiveButton(R.string.new_tab) { _, _ ->
                if (store.newTab() != null) { hideKeyboard(); showTab() } else toast(R.string.tab_limit)
            }
            .setNegativeButton(R.string.close_tab) { _, _ ->
                if (store.closeTab(active)) { hideKeyboard(); showTab() } else toast(R.string.save_error)
            }.setNeutralButton(R.string.cancel, null).show()
    }

    private fun toggleBookmark() {
        val url = committedUrl ?: return
        val before = store.isBookmarked(url)
        store.toggleBookmark(url, web?.title.orEmpty())
        val after = store.isBookmarked(url)
        toast(if (before == after) R.string.save_error else if (after) R.string.bookmarked else R.string.unbookmarked)
        syncControls()
    }

    private fun openMenu() {
        val menu = PopupMenu(this, findViewById(R.id.menu))
        menu.menu.add(0, R.id.open_history, 0, R.string.history_label)
        menu.menu.add(0, R.id.open_bookmarks, 1, R.string.bookmarks_label)
        menu.setOnMenuItemClickListener { item ->
            when (item.itemId) {
                R.id.open_history -> pickPage(R.string.history_label, store.history)
                R.id.open_bookmarks -> pickPage(R.string.bookmarks_label, store.bookmarks)
                else -> return@setOnMenuItemClickListener false
            }
            true
        }
        menu.show()
    }

    private fun pageLabel(url: String, title: String): String =
        if (title.isBlank() || title == url) url else "$title\n$url"

    private fun pickPage(title: Int, pages: List<BrowserPage>) {
        val dialog = AlertDialog.Builder(this).setTitle(title).setNegativeButton(R.string.cancel, null)
        if (pages.isEmpty()) dialog.setMessage(R.string.empty_list)
        else dialog.setItems(pages.map { pageLabel(it.url, it.title) }.toTypedArray()) { _, i ->
            hideKeyboard()
            navigate(pages[i].url)
        }
        dialog.show()
    }

    private fun retireRenderer(gone: Boolean = false) {
        val old = web ?: return
        web = null // Old callbacks must not mutate the active tab, even during disposal.
        frame.removeView(old)
        if (!gone) {
            old.stopLoading()
            old.webChromeClient = null
            old.webViewClient = WebViewClient()
        }
        old.destroy()
    }

    private fun handleSystemBack() {
        if (!::address.isInitialized) { finish(); return }
        if (address.hasFocus()) { hideKeyboard(); displayAddress(committedUrl); return }
        if (!step(-1)) finish()
    }

    @Deprecated("Used by pre-Android 13 back dispatch")
    override fun onBackPressed() = handleSystemBack()

    override fun onPause() {
        web?.onPause()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        web?.onResume()
    }

    override fun onDestroy() {
        alive = false
        retireRenderer()
        super.onDestroy()
    }

    private fun toast(message: Int) = Toast.makeText(this, message, Toast.LENGTH_SHORT).show()

    companion object { private const val BLANK = "about:blank" }
}
