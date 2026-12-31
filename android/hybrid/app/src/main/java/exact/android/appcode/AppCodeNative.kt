package exact.android

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import java.util.concurrent.atomic.AtomicBoolean

internal const val APP_CODE = true

internal object AppCodeNative {
    @JvmStatic external fun install(
        handle: Long,
        path: String?,
        classLoader: ClassLoader,
        waker: AuthFenceWaker,
        nowMs: Long,
    ): Boolean

    @JvmStatic external fun wake(handle: Long, nowMs: Long): Boolean

    @JvmStatic external fun wakeFrame(handle: Long, nowMs: Long): Boolean

    @JvmStatic external fun hasPendingLatest(handle: Long): Boolean
}

internal fun installAppCode(handle: Long, context: Context, waker: AuthFenceWaker, nowMs: Long) {
    check(installEditedAppCode(handle, context, waker, nowMs)) {
        "Could not load the compiled app code library"
    }
}

internal fun wakeAppCode(handle: Long, nowMs: Long): Boolean = AppCodeNative.wake(handle, nowMs)

/**
 * Display-frame pacer for compiled-code `latest-value` streams on Android (LLP 1279 step 5c).
 * Uses `Choreographer` while resumed and a coalesced 50 ms fallback while paused/hidden.
 * All state hangs off this per-Activity instance (P12).
 */
internal class AppCodeStreamSlot(
    private val activity: ExactActivity,
    private val owner: PressOwner,
    private val sessionHandle: () -> Long,
    private val nowMs: () -> Long,
    private val drainOwner: () -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val armed = AtomicBoolean(false)
    @Volatile private var destroyed = false
    private var choreographerPosted = false
    private var fallbackPosted = false

    private val frameCallback = Choreographer.FrameCallback {
        choreographerPosted = false
        flushOnOwner()
    }

    private val fallbackRunnable = Runnable {
        fallbackPosted = false
        flushOnOwner()
    }

    private val armOnMain = Runnable {
        if (destroyed || !armed.get()) return@Runnable
        if (activity.activityResumed) {
            if (!choreographerPosted) {
                choreographerPosted = true
                Choreographer.getInstance().postFrameCallback(frameCallback)
            }
        } else {
            if (!fallbackPosted) {
                fallbackPosted = true
                main.postDelayed(fallbackRunnable, HIDDEN_FALLBACK_MS)
            }
        }
    }

    fun scheduleIfPending(handle: Long) {
        if (destroyed || handle == 0L) return
        val pending = try {
            AppCodeNative.hasPendingLatest(handle)
        } catch (_: UnsatisfiedLinkError) {
            false
        }
        if (pending) arm()
    }

    private fun arm() {
        if (armed.compareAndSet(false, true)) {
            main.post(armOnMain)
        }
    }

    private fun flushOnOwner() {
        armed.set(false)
        if (destroyed) return
        owner.execute {
            val h = sessionHandle()
            if (h == 0L || destroyed) return@execute
            try {
                if (AppCodeNative.wakeFrame(h, nowMs())) {
                    drainOwner()
                    // A sender that keeps up with the display has its next value ready for the
                    // next frame, and asking for that frame when the value comes can miss it.
                    arm()
                } else {
                    scheduleIfPending(h)
                }
            } catch (_: UnsatisfiedLinkError) {
            }
        }
    }

    fun onPause() {
        if (destroyed) return
        if (choreographerPosted) {
            Choreographer.getInstance().removeFrameCallback(frameCallback)
            choreographerPosted = false
            if (armed.get() && !fallbackPosted) {
                fallbackPosted = true
                main.postDelayed(fallbackRunnable, HIDDEN_FALLBACK_MS)
            }
        }
    }

    fun onResume() {
        if (destroyed) return
        if (fallbackPosted) {
            main.removeCallbacks(fallbackRunnable)
            fallbackPosted = false
            if (armed.get() && !choreographerPosted) {
                choreographerPosted = true
                Choreographer.getInstance().postFrameCallback(frameCallback)
            }
        }
    }

    fun onDestroy() {
        destroyed = true
        armed.set(false)
        main.removeCallbacks(armOnMain)
        if (choreographerPosted) {
            Choreographer.getInstance().removeFrameCallback(frameCallback)
            choreographerPosted = false
        }
        if (fallbackPosted) {
            main.removeCallbacks(fallbackRunnable)
            fallbackPosted = false
        }
    }

    companion object {
        private const val HIDDEN_FALLBACK_MS = 50L
    }
}

internal fun appCodeStreamPacer(
    activity: ExactActivity,
    owner: PressOwner,
    sessionHandle: () -> Long,
    nowMs: () -> Long,
    drainOwner: () -> Unit,
): AppCodeStreamSlot = AppCodeStreamSlot(activity, owner, sessionHandle, nowMs, drainOwner)
