package exact.modules.exact_clipboard

import android.app.Activity
import android.content.ClipboardManager
import android.view.ViewTreeObserver
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

/** Only MIME types cross the module boundary, even when the clip has a label or preview. */
private fun ClipboardManager.kinds(): ClipboardKinds {
    val description = primaryClipDescription
    return ClipboardKinds(
        text = description?.hasMimeType("text/plain") == true,
        url = description?.hasMimeType("text/uri-list") == true,
        html = description?.hasMimeType("text/html") == true,
        image = description?.hasMimeType("image/*") == true,
    )
}

internal suspend fun clipboardKinds(context: ExactModuleContext, emit: suspend (ClipboardKinds) -> Unit): ClipboardKinds {
    val empty = ClipboardKinds(text = false, url = false, html = false, image = false)
    val activity = context.androidContext as? Activity ?: return empty
    return suspendCoroutine { done ->
        activity.mainExecutor.execute {
            val watch = suspend { activity.watchKinds(context, emit) ?: empty }
            watch.startCoroutine(done)
        }
    }
}

private suspend fun Activity.watchKinds(
    context: ExactModuleContext,
    emit: suspend (ClipboardKinds) -> Unit,
): ClipboardKinds? {
    if (context.androidContext !== this) return null
    val board = getSystemService(ClipboardManager::class.java)
    val tree = window.decorView.viewTreeObserver
    var open = true
    var focused = false
    var waiting: Continuation<Unit>? = null
    var latest: ClipboardKinds? = null
    fun wake() {
        val reader = waiting
        waiting = null
        reader?.resume(Unit)
    }
    val listener = ClipboardManager.OnPrimaryClipChangedListener {
        if (open && focused && context.androidContext === this) {
            latest = board.kinds()
            wake()
        }
    }
    val focus = ViewTreeObserver.OnWindowFocusChangeListener { active ->
        if (active != focused && context.androidContext === this) {
            focused = active
            if (active) {
                board.addPrimaryClipChangedListener(listener)
                listener.onPrimaryClipChanged()
            } else {
                board.removePrimaryClipChangedListener(listener)
            }
        }
    }
    tree.addOnWindowFocusChangeListener(focus)
    try {
        context.onStop {
            // Session teardown can call onStop from a worker.
            mainExecutor.execute {
                open = false
                wake()
            }
        }
        if (open) focus.onWindowFocusChanged(hasWindowFocus())
        var sent: ClipboardKinds? = null
        while (open) {
            val next = latest
            if (next == sent) {
                suspendCoroutine { waiting = it }
            } else {
                sent = next
                emit(checkNotNull(next))
            }
        }
    } finally {
        if (focused) board.removePrimaryClipChangedListener(listener)
        val current = if (tree.isAlive) tree else window.decorView.viewTreeObserver
        if (current.isAlive) current.removeOnWindowFocusChangeListener(focus)
    }
    return latest
}
