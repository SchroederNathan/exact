package exact.android

import android.net.Uri
import android.webkit.*
import java.util.UUID

internal const val FRAME_FORMS = true

internal open class FrameClient(
    page: FrameDocument,
    dispose: () -> Unit,
    send: (Int, String, String, String) -> Unit,
) : PageClient(page, dispose, send) {
    private val nonce = if (page.inline && page.partition.isEmpty() && page.listens(FrameDocument.NAVIGATE)) {
        UUID.randomUUID().toString()
    } else null
    val forms get() = nonce != null

    fun console(view: WebView, message: String) {
        if (nonce == null || !message.startsWith("$nonce:") || view.url?.startsWith(url) != true) return
        val address = message.substringAfter(':')
        if (address.startsWith(url) || '\n' in address) return
        val parsed = Uri.parse(address)
        if (FrameDocument.link(parsed.scheme) && !parsed.host.isNullOrEmpty()) {
            send(FrameDocument.FORM, "", "", address)
        }
    }

    override fun document(): WebResourceResponse {
        if (nonce == null) return super.document()
        val html = page.inlineHtml().decodeToString()
        val fallback = !page.scripts && html.contains("<noscript", ignoreCase = true)
        // WebView skips shouldOverrideUrlLoading for POST.
        val policy = buildString {
            append("sandbox allow-popups allow-forms allow-scripts; form-action 'none'; frame-src 'none'; object-src 'none'")
            if (!page.scripts) append("; script-src 'nonce-$nonce'")
        }
        val script = """<script nonce="$nonce">${formObserver(nonce, page.scripts)}</script>"""
        val end = page.doctypeEnd(html)
        val body = if (fallback) {
            // Parse noscript with scripting off before mounting the fallback.
            val text = html.replace("&", "&amp;").replace("<", "&lt;")
            """${html.take(end)}<textarea hidden id="$nonce">$text</textarea>$script"""
        } else StringBuilder(html).insert(end, script).toString()
        val headers = mapOf("Content-Security-Policy" to policy)
        return WebResourceResponse("text/html", "UTF-8", 200, "OK", headers, body.byteInputStream())
    }
}

private fun formObserver(nonce: String, scripts: Boolean) = """
(() => {
  document.currentScript?.remove()
  if (!$scripts) {
    const source = document.getElementById("$nonce")
    if (source) addEventListener("DOMContentLoaded", () => {
      const page = new DOMParser().parseFromString(source.value, "text/html")
      for (const fallback of page.querySelectorAll("noscript")) fallback.replaceWith(...fallback.childNodes)
      document.replaceChild(page.documentElement, document.documentElement)
    })
  }
  const report = console.info.bind(console)
  const now = performance.now.bind(performance)
  const listen = Function.call.bind(EventTarget.prototype.addEventListener)
  const read = Function.call.bind(Element.prototype.getAttribute)
  // A direct submission skips the event and can interrupt the initial load
  // even when the content policy blocks its request. Keep local dialogs.
  const submit = HTMLFormElement.prototype.submit
  HTMLFormElement.prototype.submit = function() {
    if (read(this, "method")?.toLowerCase() === "dialog") submit.call(this)
  }
  let until = 0
  if ($scripts) addEventListener("click", e => {
    if (e.isTrusted && e.detail > 0) until = now() + 500
  }, true)
  // WebView can report a GET with its field values before checking form-action.
  // Cancel synchronously where propagation stops, or at the end of bubbling.
  const finish = e => {
    if (!e.isTrusted || e.defaultPrevented || (!e.cancelBubble && e.currentTarget !== window)) return
    const attr = name => (e.submitter && read(e.submitter, "form" + name)) ?? read(e.target, name)
    if (attr("method")?.toLowerCase() === "dialog") return
    e.preventDefault()
    if ($scripts && now() >= until) return
    until = 0
    const target = attr("target") ?? document.querySelector("base[target]")?.target
    if (target && target.toLowerCase() !== "_self") return
    const action = attr("action")
    if (!action) return
    let address
    try { address = new URL(action, document.baseURI) } catch { return }
    if (address.protocol === "https:" || address.protocol === "http:") report("$nonce:" + address.href)
  }
  addEventListener("submit", e => {
    if (e.isTrusted) for (const node of e.composedPath()) listen(node, "submit", finish)
  }, true)
})()
"""
