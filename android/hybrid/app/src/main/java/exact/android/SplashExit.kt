package exact.android

import android.annotation.TargetApi
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.window.SplashScreenView

/** One activity's splash, driven only by the UI thread. */
internal class SplashExit(
    private val post: (Runnable, Long) -> Boolean,
    private val cancel: (Runnable) -> Unit,
    clearBackground: () -> Unit,
) {
    private var ready = false
    private var removeView: (() -> Unit)? = null
    private var hideCopy: (() -> Unit)? = null
    private val dismiss = Runnable { finish() }
    var backgroundCleared = false
        private set

    // Both windows can commit.
    private var firstFrame: Runnable? = Runnable {
        if (!backgroundCleared) {
            backgroundCleared = true
            clearBackground()
        }
    }

    /** Whether the window's next frame has the page. */
    val hasPage get() = firstFrame == null

    fun afterApply(scene: SceneState): Runnable? {
        val frame = firstFrame ?: return null
        if (scene.nodes.isEmpty()) return null
        if (scene.nodes.size == 1) {
            val root = scene.roots.singleOrNull()?.let(scene.nodes::get)
            if (root != null && root.kind == KIND_BOX && !root.isDialogRoot && root.children.isEmpty()) return null
        }
        firstFrame = null
        hideCopy?.invoke()
        hideCopy = null
        finish()
        return frame
    }

    /**
     * Android added its splash to the window, which `hide` hides. It gives that to the app some frames later, in
     * [handoff], and the page can be there before.
     */
    fun attached(hide: () -> Unit) {
        if (hasPage) hide() else hideCopy = hide
    }

    fun handoff(separateWindow: Boolean = false, remove: () -> Unit) {
        if (ready || separateWindow) {
            remove()
            return
        }
        removeView = remove
        if (!post(dismiss, 1_000L)) finish()
    }

    fun finish() {
        ready = true
        val remove = removeView ?: return
        removeView = null
        cancel(dismiss)
        remove()
    }
}

/**
 * Hides the splash that Android adds to a window once that has the page. Android can take its own splash window away a
 * frame before this one is drawn, and a page that is there already would show, then be covered again.
 */
@TargetApi(31)
internal fun hideLateSplash(window: Window, exit: SplashExit) {
    (window.decorView as ViewGroup).setOnHierarchyChangeListener(object : ViewGroup.OnHierarchyChangeListener {
        override fun onChildViewAdded(parent: View, child: View) {
            if (child is SplashScreenView) exit.attached { child.visibility = View.INVISIBLE }
        }

        override fun onChildViewRemoved(parent: View, child: View) = Unit
    })
}
