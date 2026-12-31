@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.webkit.WebView

internal const val FRAME_FORMS = false
internal typealias FrameClient = PageClient
internal val FrameClient.forms get() = false
internal fun FrameClient.console(view: WebView, message: String) = Unit
