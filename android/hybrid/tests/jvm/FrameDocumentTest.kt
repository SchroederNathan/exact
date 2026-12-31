package exact.android

import android.webkit.ConsoleMessage

internal object FrameDocumentTest {
    @JvmStatic
    fun mount(canvas: ExactCanvasView) {
        val scene = canvas.scene
        val root = android.widget.FrameLayout(canvas.context)
        root.addView(canvas)
        val reports = mutableListOf<Pair<Int, String>>()
        val host = ExactFrameHost(root, scene, canvas) { _, _, _, kind, value -> reports.add(kind to value) }
        fun taken() = reports.toList().also { reports.clear() }
        scene.videoTailHook = host
        fun show(declared: String, veto: Boolean = false, flags: Int = 63, policy: Byte = 2) {
            val source = declared.toByteArray()
            val frame = java.nio.ByteBuffer.allocate(22 + source.size).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            frame.putInt(0x46575845).putInt(3).put((if (veto) 100 else flags).toByte()).putInt(source.size).put(source)
            if (veto) frame.putInt(0).putInt(0).put(policy)
            frame.flip()
            host(frame)
        }
        val declared = " https://example.com/"
        val node = scene.nodes.getValue(3)
        node.kind = KIND_FRAME
        node.borderLeft = 20f
        node.borderTop = 10f
        show(declared)
        check(canvas.previewConflictCheck()?.invoke(1) == true)
        host.sync()
        check(root.indexOfChild(canvas) == 1)
        val mount = root.getChildAt(0) as android.widget.FrameLayout
        check(mount.pivotX == node.width / 2 - 20 && mount.pivotY == node.height / 2 - 10)
        val web = mount.getChildAt(0) as android.webkit.WebView
        check(web.settings.javaScriptEnabled && web.url == "https://example.com/")
        val client = web.webViewClient
        fun line(event: Int, bits: Int, url: String, rest: String = "\n\n\n") = 3 to "$event\n$bits\n$url\n$rest\n$declared"
        fun load(url: String, bits: Int) {
            web.loadUrl(url)
            client.onPageStarted(web, url, null)
            client.doUpdateVisitedHistory(web, url, false)
            repeat(2) { client.onPageFinished(web, url) }
            check(taken() == listOf(line(2, bits or 4, url), 21 to declared, line(3, bits, url)))
        }
        load("https://example.com/", 0)
        load("https://example.com/next", 1)

        fun command(kind: Int, delta: Int = 0, url: String = "") {
            val text = url.toByteArray()
            val tail = java.nio.ByteBuffer.allocate(17 + text.size).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            tail.putInt(0x52575845).putInt(3).put(kind.toByte()).putInt(delta).putInt(text.size).put(text).flip()
            host(tail)
            host.sync()
        }
        val next = "https://example.com/next"
        command(2, delta = -1)
        check(web.url == "https://example.com/" && web.canGoForward())
        command(2, delta = 1)
        check(web.url == next && taken().isEmpty())
        command(2, delta = 5)
        check(taken() == listOf(line(4, 1, next, "\n\nInvalidStateError\nno history entry at 5")))
        for (url in listOf("file:///private", "javascript:run()", "mailto:a@example.com", "https:", "http:/", "https://", "")) {
            command(1, url = url)
            check(web.url == next && taken().single().second.contains("NotSupportedError"))
        }
        for (url in listOf("http:example.com/slashes", "https:/example.com/slashes")) {
            command(1, url = url)
            check(web.url == url && taken().isEmpty())
            command(2, delta = -1)
        }
        // A load that has not started ends once when it is stopped.
        command(1, url = " https://example.com/slow ")
        check(web.url == "https://example.com/slow")
        repeat(2) { command(3) }
        check(taken().single().second.contains("\nAbortError\nstopLoading\n"))
        fun request(url: String, main: Boolean = true, pressed: Boolean = true, redirect: Boolean = false) =
            object : android.webkit.WebResourceRequest {
                override fun getUrl() = android.net.Uri.parse(url)
                override fun isForMainFrame() = main
                override fun hasGesture() = pressed
                override fun isRedirect() = redirect
                override fun getMethod() = "GET"
                override fun getRequestHeaders() = emptyMap<String, String>()
            }
        val missing = "https://example.com/missing"
        val answer = android.webkit.WebResourceResponse("text/html", "UTF-8", 404, "Missing", emptyMap(), null)
        val error = { url: String, main: Boolean -> client.onReceivedHttpError(web, request(url, main), answer) }
        val start = { client.onPageStarted(web, missing, null) }
        val shown = { client.doUpdateVisitedHistory(web, missing, false) }
        val finish = { client.onPageFinished(web, missing) }
        web.loadUrl(missing)
        // WebView sends an HTTP error first and shows the page of a network error last.
        for (order in listOf(
            listOf({ error(missing, true) }, start, shown, finish, finish),
            listOf(start, { error(missing, true) }, finish, shown, finish),
        )) {
            error("$missing.png", false)
            order.forEach { it() }
            val reports = taken()
            check(reports.size == 2 && reports[0].second.startsWith("2\n"))
            check(reports[1] == line(4, 1, missing, "\n\nNetworkError\nHTTP 404"))
        }
        fun <T> platform(type: Class<T>) = type.getConstructor().newInstance()
        val offline = platform(android.webkit.WebResourceError::class.java)
        start()
        client.onReceivedError(web, request("$missing.png", main = false), offline)
        client.onReceivedError(web, request(missing), offline)
        finish()
        shown()
        check(taken().last() == line(4, 1, missing, "\n\nNetworkError\nnet::ERR_FAILED"))
        // A stop between the end of a failed load and its page still reports how the load ended.
        listOf(start, { error(missing, true) }, finish).forEach { it() }
        command(3)
        shown()
        check(taken().map { it.second.substringBefore('\n') } == listOf("4", "2"))
        // An unfinished document that another replaces reports no success.
        client.onPageStarted(web, web.url, null)
        command(1, url = next)
        client.onPageFinished(web, next)
        check(taken().isEmpty())
        // A title is news once. The address that WebView gives an untitled page is no title.
        fun title(value: String) {
            web.javaClass.getMethod("setTitle", String::class.java).invoke(web, value)
            repeat(2) { web.webChromeClient!!.onReceivedTitle(web, value) }
        }
        title("Next")
        check(taken() == listOf(line(2, 1, next, "\nNext\n\n")))
        title("example.com/next")
        check(taken() == listOf(line(2, 1, next)))

        fun link(url: String, main: Boolean = true, pressed: Boolean = true, redirect: Boolean = false) =
            client.shouldOverrideUrlLoading(web, request(url, main, pressed, redirect))
        check(!link(next, main = false) && !link(next, pressed = false) && !link(next, redirect = true))
        check(link("mailto:a@example.com") && taken().isEmpty())
        check(!link("https://example.com/b"))
        check(taken() == listOf(line(1, 1, next, "https://example.com/b\n\n\n")))
        scene.nodes.remove(node.id)
        host.sync()
        check(root.childCount == 1 && web.url == null)
        command(3)
        check(taken().isEmpty())
        // Only the page of inline HTML has a private address. A later page can name it.
        scene.nodes[node.id] = node
        show("data:text/html,Home", flags = 63 xor (2 shl FrameDocument.NAVIGATE))
        host.sync()
        val inline = (root.getChildAt(0) as android.widget.FrameLayout).getChildAt(0) as android.webkit.WebView
        check(!inline.webViewClient.shouldOverrideUrlLoading(inline, request(next)))
        val private = inline.url
        fun visit(url: String): String {
            inline.loadUrl(url)
            inline.webViewClient.doUpdateVisitedHistory(inline, url, false)
            return taken().single().second.split('\n')[2]
        }
        check(visit("$private#top") == "about:blank#top")
        check(visit("https://example.com/?from=$private") == "https://example.com/?from=$private")
        command(1, url = "ABOUT:BLANK")
        check(inline.url == "ABOUT:BLANK" && taken().isEmpty())
        val gone = platform(android.webkit.RenderProcessGoneDetail::class.java)
        check(inline.webViewClient.onRenderProcessGone(inline, gone) && root.childCount == 1)
        check(taken().single().second.contains("\ncrashed\nthe page's renderer ended\n"))
        command(1, url = next)
        check(inline.url == null && taken().isEmpty())
        show(declared, veto = true)
        host.sync()
        val tab = (root.getChildAt(0) as android.widget.FrameLayout).getChildAt(0) as android.webkit.WebView
        val policyClient = tab.webViewClient
        check(!policyClient.shouldOverrideUrlLoading(tab, request(next, main = false)))
        for ((bits, navigation) in listOf(
            64 to request(next),
            16 to request(next, pressed = false),
            32 to request(next, redirect = true),
        )) {
            check(policyClient.shouldOverrideUrlLoading(tab, navigation))
            check(taken() == listOf(line(1, bits, declared.trim(), "$next\n\n\n")))
        }
        command(1, url = next)
        check(tab.url == next && taken().isEmpty())
        val message = "data:text/html,Message"
        show(message, veto = true)
        host.sync()
        val reader = (root.getChildAt(0) as android.widget.FrameLayout).getChildAt(0) as android.webkit.WebView
        val gate = reader.webViewClient
        val address = reader.url!!
        check(gate.shouldOverrideUrlLoading(reader, request(next)))
        check(taken() == listOf(3 to "1\n0\nabout:blank\n$next\n\n\n\n$message"))
        check(gate.shouldOverrideUrlLoading(reader, request(next, redirect = true)))
        check(gate.shouldOverrideUrlLoading(reader, request(next, pressed = false)))
        check(!gate.shouldOverrideUrlLoading(reader, request("$address#note")))
        check(taken().isEmpty())
        val response = gate.shouldInterceptRequest(reader, request(address))!!
        val policy = response.responseHeaders.getValue("Content-Security-Policy")
        check(reader.settings.javaScriptEnabled && "script-src 'nonce-" in policy)
        check("form-action 'none'" in policy && "allow-forms" in policy && "unsafe-inline" !in policy)
        val nonce = policy.substringAfter("script-src 'nonce-").substringBefore("'")
        val html = response.data.bufferedReader().use { it.readText() }
        check("<script nonce=\"$nonce\">" in html && html.endsWith("</script>Message"))
        check("addEventListener(\"submit\"" in html && "$nonce:" in html)
        for (text in listOf("other:$next", "$nonce:$address", "$nonce:mailto:reply", "$nonce:$next")) {
            val record = ConsoleMessage(text, address, 1, ConsoleMessage.MessageLevel.LOG)
            check(reader.webChromeClient!!.onConsoleMessage(record))
        }
        check(taken() == listOf(3 to "1\n8\nabout:blank\n$next\n\n\n\n$message"))
        command(1, url = next)
        check(reader.url == address)
        check(taken().single().second.split('\n')[5] == "NotSupportedError")
        for (path in listOf("", "page", "foo", "?q")) {
            check(gate.shouldOverrideUrlLoading(reader, request(address + path)))
        }
        check(taken().isEmpty())
        check(!reader.settings.supportMultipleWindows())
        show(message, veto = true, policy = 6)
        host.sync()
        val opted = (root.getChildAt(0) as android.widget.FrameLayout).getChildAt(0) as android.webkit.WebView
        for ((bits, navigation) in listOf(
            16 to request(next, pressed = false),
            32 to request(next, redirect = true),
            64 to request(next),
        )) {
            check(opted.webViewClient.shouldOverrideUrlLoading(opted, navigation))
            check(taken() == listOf(3 to "1\n$bits\nabout:blank\n$next\n\n\n\n$message"))
        }
        check(!opted.webViewClient.shouldOverrideUrlLoading(opted, request("${opted.url}#note")))
        check(taken().isEmpty())
        for (scripts in 0..1) {
            show(message, flags = (2 shl FrameDocument.NAVIGATE) or scripts)
            host.sync()
            val view = (root.getChildAt(0) as android.widget.FrameLayout).getChildAt(0) as android.webkit.WebView
            val client = view.webViewClient
            val home = view.url!!
            for (link in listOf(next, "https://other.example/")) {
                check(client.shouldOverrideUrlLoading(view, request(link)))
                check(taken() == listOf(3 to "1\n0\nabout:blank\n$link\n\n\n\n$message"))
            }
            check(client.shouldOverrideUrlLoading(view, request(next, pressed = false)))
            check(client.shouldOverrideUrlLoading(view, request(next, redirect = true)))
            check(!client.shouldOverrideUrlLoading(view, request("$home#note")))
            check(taken().isEmpty() && !view.settings.supportMultipleWindows())
            val policy = client.shouldInterceptRequest(view, request(home))!!.responseHeaders.getValue("Content-Security-Policy")
            check("allow-scripts" in policy && "allow-forms" in policy)
            check(("script-src 'nonce-" in policy) == (scripts == 0))
            check("form-action 'none'" in policy && "frame-src 'none'" in policy)
        }
        scene.nodes.remove(node.id)
        host.sync()
        check(canvas.previewConflictCheck()?.invoke(1) != true)
    }

    @JvmStatic
    fun main(args: Array<String>) {
        val page = FrameDocument("data:text/html,Credits", flags = 2)
        check(!page.scripts && page.listens(FrameDocument.LOAD) && !page.listens(FrameDocument.CHANGED))
        check(page.inline && page.canLoad)
        check(!page.copy(source = "file:///private/index.html").canLoad)
        val active = FrameDocument("https://example.com/", flags = 1)
        check(active.canLoad && active.scripts && !active.listens(FrameDocument.LOAD))
        val padded = active.copy(source = " https://example.com/ ")
        check(padded.canLoad && padded.address == active.source)
        check(FrameDocument.link("https") && FrameDocument.link("http"))
        check(FrameDocument.link("hTTps") && FrameDocument.link("HTTP"))
        check(!FrameDocument.link("javascript") && !FrameDocument.link("file"))
        check(!FrameDocument.link("JavaScript") && !FrameDocument.link(null))
        val html = "<!doctype html><script>run()</script>"
        fun decode(body: String) = page.copy(source = "data:text/html$body").inlineHtml().decodeToString()
        check(decode(",width:100%; 50% off%20A+B%25") == "width:100%; 50% off A+B%")
        check(decode(";base64,SGVsbG8%3D") == "Hello")
        val guarded = page.copy(source = "data:text/html,$html", flags = 1).inlineHtml().decodeToString()
        check(guarded.startsWith("<!doctype html><script>") && guarded.endsWith("<script>run()</script>"))
        check(guarded.indexOf(LINK_POLICY) in 0 until guarded.indexOf("run()"))
        fun finish() = page.finish("https://example.com/", "https://example.com/")
        check(finish() == null)
        page.start()
        check(finish() == "" && finish() == null)
        page.start()
        page.fail("https://example.com/", "offline", answered = false)
        check(finish() == null && page.commit() == "offline")
        check(page.title("Webpage not available", "https://example.com/") == "")
        page.start()
        check(page.title("Home", "https://example.com/") == "Home")
        var disposed = false
        check(page.rendererGone { disposed = true })
        page.start()
        check(disposed && page.gone && finish() == null)
    }
}
