package android.app

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent

class Activity : Context() {
    val window = android.view.Window()
    var mainExecutor = java.util.concurrent.Executor { it.run() }
    var focused = true
        set(value) {
            field = value
            window.decorView.viewTreeObserver.observer?.onWindowFocusChanged(value)
        }

    fun hasWindowFocus() = focused
    val clipboard = ClipboardManager()
    val isDestroyed = false
    val isFinishing = false
    fun requestPermissions(names: Array<String>, code: Int): Unit = error("Unexpected permission")
    fun startActivityForResult(intent: Intent, code: Int): Unit = error("Unexpected activity")
    fun finishActivity(code: Int): Unit = error("Unexpected activity")

    @Suppress("UNCHECKED_CAST")
    override fun <T> getSystemService(type: Class<T>): T = clipboard.takeIf(type::isInstance) as T
}
