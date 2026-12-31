package exact.android

import android.graphics.Bitmap
import android.util.Log
import android.webkit.*
import java.util.UUID

internal open class PageClient(
    protected val page: FrameDocument,
    private val dispose: () -> Unit,
    protected val send: (Int, String, String, String) -> Unit,
) : WebViewClient() {
    val url = if (page.inline) "https://${UUID.randomUUID()}.exact.invalid/" else page.address

    protected open fun document() =
        WebResourceResponse("text/html", "UTF-8", 200, "OK", emptyMap(), page.inlineHtml().inputStream())

    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
        if (!page.inline || !request.isForMainFrame || request.url.toString() != url) return null
        return try {
            document()
        } catch (_: IllegalArgumentException) {
            WebResourceResponse("text/html", "UTF-8", 400, "Bad data", emptyMap(), null)
        }
    }

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        if (FrameDocument.link(request.url.scheme)) {
            if (!request.isForMainFrame) return false
            val destination = request.url.toString()
            if (page.inline && page.veto && destination.startsWith(url)) return !destination.startsWith("$url#")
            if (page.reportsAll) {
                // WebView cannot suspend the request. The app can start a fresh GET.
                val kind = when {
                    request.isRedirect -> FrameDocument.REDIRECT
                    request.hasGesture() -> FrameDocument.PRESS
                    else -> FrameDocument.AUTOMATIC
                }
                send(kind, "", "", destination)
                return true
            }
            if (request.hasGesture() && !request.isRedirect) {
                send(FrameDocument.NAVIGATE, "", "", destination)
            }
            if (page.veto) return true
            page.ask()
            return false
        }
        Log.w(FRAME_TAG, BLOCKED)
        return true
    }

    override fun onPageStarted(view: WebView, url: String, icon: Bitmap?) = page.start()

    override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
        val failure = page.commit()
        send(FrameDocument.CHANGED, "", "", "")
        if (failure != null) failed(failure)
    }

    override fun onPageCommitVisible(view: WebView, url: String) {
        if (page.scripts && page.partition.isEmpty() && (!page.inline || url != this.url)) view.evaluateJavascript(LINK_POLICY, null)
    }

    override fun onPageFinished(view: WebView, url: String) {
        val failure = page.finish(url, view.url) ?: return
        if (failure.isNotEmpty()) return failed(failure)
        // The document can have reached its height before it loaded.
        if (page.fits) view.requestLayout()
        send(FrameDocument.LOAD, "", "", "")
        send(FrameDocument.SUCCEEDED, "", "", "")
    }

    private fun failed(reason: String) {
        Log.w(FRAME_TAG, "iframe load failed ($reason)")
        send(FrameDocument.FAILED, "NetworkError", reason, "")
    }

    private fun failed(request: WebResourceRequest, reason: String, answered: Boolean) {
        if (request.isForMainFrame) page.fail(request.url.toString(), reason, answered)
    }

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
        failed(request, error.description.toString(), answered = false)

    override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, response: WebResourceResponse) =
        failed(request, "HTTP ${response.statusCode}", answered = true)

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        Log.w(FRAME_TAG, "iframe renderer exited")
        page.stop()
        send(FrameDocument.FAILED, "crashed", "the page's renderer ended", "")
        return page.rendererGone(dispose)
    }
}
