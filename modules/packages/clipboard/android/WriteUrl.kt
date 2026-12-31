package exact.modules.exact_clipboard

import android.content.ClipData
import android.os.TransactionTooLargeException
import exact.android.ExactCallFailure
import exact.android.ExactModuleContext

private val scheme = Regex("[A-Za-z][A-Za-z0-9+.-]*")

private fun escaped(value: String) = buildString {
    for (char in value) when (char) {
        '&' -> append("&amp;")
        '<' -> append("&lt;")
        '>' -> append("&gt;")
        '"' -> append("&quot;")
        '\'' -> append("&#39;")
        '\u0000' -> append('\uFFFD')
        else -> append(char)
    }
}

/** The URI list is text. Passing a content URI as Item.uri could grant access to a file. */
internal suspend fun writeUrl(context: ExactModuleContext, url: String, title: String?) {
    val colon = url.indexOf(':')
    if (colon <= 0 || colon == url.lastIndex || !scheme.matches(url.take(colon)) ||
        url.any { it <= ' ' || it == '\u007f' }
    ) {
        throw ExactCallFailure("INVALID_URL", "Use an absolute address without spaces or control characters")
    }
    val label = title?.takeIf { it.isNotEmpty() }
    val bytes = sentBytes(url) + sentBytes(label)
    if (bytes > MAX_CLIP_BYTES) throw TransactionTooLargeException()
    val html = if (label != null && listOf("https://", "http://", "mailto:").any { url.startsWith(it, true) }) {
        """<a href="${escaped(url)}">${escaped(label)}</a>"""
    } else null
    if (bytes + sentBytes(html) > MAX_CLIP_BYTES) throw TransactionTooLargeException()
    val types = if (html == null) arrayOf("text/plain", "text/uri-list")
        else arrayOf("text/plain", "text/uri-list", "text/html")
    val item = ClipData.Item(url, html, null, null)
    write(context, ClipData(label, types, item), null, null)
}
