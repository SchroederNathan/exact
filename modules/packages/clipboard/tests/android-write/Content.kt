package android.content

import android.os.Build
import android.os.PersistableBundle

abstract class Context {
    abstract fun <T> getSystemService(type: Class<T>): T

    companion object {
        const val CLIPBOARD_SERVICE = "clipboard"
    }
}

class ClipboardManager {
    fun interface OnPrimaryClipChangedListener {
        fun onPrimaryClipChanged()
    }

    var listener: OnPrimaryClipChangedListener? = null
    fun addPrimaryClipChangedListener(value: OnPrimaryClipChangedListener) {
        listener = value
    }

    fun removePrimaryClipChangedListener(value: OnPrimaryClipChangedListener) {
        check(listener === value)
        listener = null
    }

    var primaryClipDescription: ClipDescription? = null
        set(value) {
            field = value
            listener?.onPrimaryClipChanged()
        }

    var clip: ClipData? = null

    /** The system's refusal ends an app that does not catch it. */
    fun setPrimaryClip(value: ClipData) {
        check(Thread.currentThread().name != "main") { "wrote on the main thread" }
        val item = value.getItemAt(0)
        val width = if (Build.VERSION.SDK_INT < 30) Charsets.UTF_16LE else Charsets.UTF_8
        val sent = listOfNotNull(value.description.label, item.text, item.htmlText).sumOf { it.toString().toByteArray(width).size }
        check(sent < (1 shl 20)) { "data parcel size $sent bytes" }
        clip = value
        primaryClipDescription = value.description
    }
}

class ClipDescription(val label: CharSequence?, private val types: Array<String>) {
    fun hasMimeType(type: String) = types.any { it == type || type == "image/*" && it.startsWith("image/") }
    var extras: PersistableBundle? = null
}

class ClipData(label: CharSequence?, types: Array<String>, private val item: Item) {
    class Item(val text: CharSequence, val htmlText: String?, val intent: Intent? = null, val uri: android.net.Uri? = null)

    val description = ClipDescription(label, types)
    fun getItemAt(index: Int) = listOf(item)[index]

    companion object {
        @JvmStatic
        fun newPlainText(label: CharSequence, text: CharSequence) = ClipData(label, arrayOf("text/plain"), Item(text, null))

        @JvmStatic
        fun newHtmlText(label: CharSequence, text: CharSequence, html: String) = ClipData(label, arrayOf("text/plain", "text/html"), Item(text, html))
    }
}
