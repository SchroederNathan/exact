package exact.android

import android.animation.ValueAnimator
import android.os.SystemClock
import java.nio.ByteBuffer
import kotlin.math.exp
import kotlin.math.roundToInt

internal const val CANVAS_PRESS = true
private const val EXPF = 0x46505845 // ASCII EXPF in the little-endian scene buffer.
private const val OPACITY = 1
private const val ABSOLUTE = 2
private const val SCALE = 4
private const val BACKGROUND = 8

/** A complete Table::PressFeedback for the current paint, in the node's local colour scheme. */
internal class PressStyle(val flags: Int, val opacity: Float, val scale: Float, val background: Int) {
    init {
        check(flags in 1..15 && (flags and ABSOLUTE == 0 || flags and OPACITY != 0))
        check(opacity in 0f..1f && (flags and OPACITY != 0 || opacity == 1f))
        check(scale.isFinite() && scale > 0f && (flags and SCALE != 0 || scale == 1f))
        check(flags and BACKGROUND != 0 || background == 0)
    }

    fun alpha(base: Float, progress: Float): Float {
        if (flags and OPACITY == 0) return base
        val target = if (flags and ABSOLUTE != 0) opacity else base * opacity
        return base + (target - base) * progress
    }

    fun fill(base: Int, progress: Float): Int {
        if (progress == 0f || flags and BACKGROUND == 0) return base
        if (progress == 1f) return background
        // Interpolate premultiplied colours, including a transition to transparent.
        val a = (base ushr 24) * (1f - progress)
        val b = (background ushr 24) * progress
        if (a + b < 0.5f) return 0
        fun channel(shift: Int): Int {
            val from = base ushr shift and 255
            val to = background ushr shift and 255
            return ((a * from + b * to) / (a + b)).roundToInt() shl shift
        }
        return ((a + b).roundToInt() shl 24) or channel(16) or channel(8) or channel(0)
    }
}

abstract class PressNode : KeyframeNode() {
    internal var pressStyle: PressStyle? = null
    internal var pressMotion: PressMotion? = null
    internal var pressPaintStamp = 0
    internal var pressEpoch = 0
        private set

    internal fun clearPressStamp() { pressPaintStamp = 0 }

    internal fun replacePressPaint(stamp: Int) {
        pressPaintStamp = stamp
        pressStyle = null
    }

    internal fun retirePress() {
        pressEpoch++
        pressMotion?.retire()
        replacePressPaint(0)
    }

    internal fun pressedOpacity(base: Float) = pressMotion?.let { pressStyle?.alpha(base, it.progress) } ?: base
    internal fun pressedBackground(base: Int) = pressMotion?.let { pressStyle?.fill(base, it.progress) } ?: base
}

internal fun SceneState.readPressFeedback(buf: ByteBuffer, stamp: Int) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != EXPF) return
    buf.int
    check(buf.remaining() >= 4) { "Truncated EXPF count" }
    val count = buf.int
    check(stamp != 0 && count > 0 && count <= buf.remaining() / 24) { "Invalid EXPF count" }
    repeat(count) {
        val node = checkNotNull(nodes[buf.int]) { "Unknown EXPF node" }
        check(node.generation == buf.int && node.pressPaintStamp == stamp && node.pressStyle == null) {
            "Stale or duplicate EXPF paint"
        }
        node.pressStyle = PressStyle(buf.int, buf.float, buf.float, buf.int)
    }
}

/** Critically damped Android press spring, k = 1500. No idle frame callback. */
internal fun pressProgress(elapsedMs: Long): Float {
    if (elapsedMs >= 256L) return 1f
    val t = 0.03872983346207417 * elapsedMs.coerceAtLeast(0)
    return (1.0 - (1.0 + t) * exp(-t)).toFloat()
}

/** One feedback owner on the same tap clock as the surface's bounded Material ripple. */
internal abstract class PressMotion : Runnable {
    private var view: ExactCanvasView? = null
    private var scene: SceneState? = null
    private var target: SceneNode? = null
    private var captured: SceneNode? = null
    private var epoch = 0
    private var start = 0L
    private var releaseFrom = -1f
    private var sampled = false
    private val pose = GestureController.TransformState()
    internal var progress = 0f
        private set
    internal val feedbackActive get() = target != null

    internal fun capturePress(node: SceneNode?) {
        captured = node
        epoch = node?.pressEpoch ?: 0
    }

    internal fun ownsMount(node: SceneNode) = captured === node && epoch == node.pressEpoch

    internal fun startFeedback(view: ExactCanvasView, scene: SceneState, target: SceneNode) {
        if (target.pressStyle == null) return
        target.pressMotion?.cancelFeedback()
        this.view = view
        this.scene = scene
        this.target = target
        target.pressMotion = this
        start = SystemClock.uptimeMillis()
        releaseFrom = -1f
        sampled = false
        run()
    }

    internal fun releaseFeedback() {
        val surface = view ?: return
        surface.removeCallbacks(this)
        // An up before the first frame (including a deferred scroll tap) still shows a press.
        if (!sampled) {
            progress = 1f
            refreshFeedback()
        }
        releaseFrom = progress
        start = SystemClock.uptimeMillis()
        if (sampled && !ValueAnimator.areAnimatorsEnabled()) cancelFeedback()
        else surface.postOnAnimation(this)
    }

    final override fun run() {
        val surface = view ?: return
        val t = if (ValueAnimator.areAnimatorsEnabled()) pressProgress(SystemClock.uptimeMillis() - start) else 1f
        if (releaseFrom >= 0f && t == 1f) return cancelFeedback()
        progress = if (releaseFrom < 0f) t else releaseFrom * (1f - t)
        sampled = progress > 0f
        refreshFeedback()
        if (t < 1f) surface.postOnAnimation(this)
    }

    internal fun syncFeedback(view: ExactCanvasView, scene: SceneState, node: SceneNode, held: Boolean) {
        if (node.pressStyle == null) cancelFeedback()
        else if (target != null) refreshFeedback()
        else if (held) startFeedback(view, scene, node)
    }

    private fun refreshFeedback() {
        val node = target ?: return
        scene?.markEnclosingRowDirty(node.id)
        view?.layoutFrame()
    }

    internal fun cancelFeedback() {
        val node = target ?: return
        val surface = view
        val current = scene
        retire()
        current?.markEnclosingRowDirty(node.id)
        surface?.layoutFrame()
    }

    // Called during a scene transaction, before any observer can see the replacement mount.
    internal fun retire() {
        view?.removeCallbacks(this)
        target?.pressMotion = null
        target = null
        view = null
        scene = null
        progress = 0f
    }

    /** Multiply the latest presented pose. Never write into a gesture or animation sample. */
    internal fun pressPose(id: Int, base: GestureController.TransformState?): GestureController.TransformState? {
        val node = target ?: return base
        if (node.id != id) return base
        val style = node.pressStyle ?: return base
        if (style.scale == 1f) return base
        pose.tx = base?.tx ?: 0f
        pose.ty = base?.ty ?: 0f
        pose.scale = (base?.scale ?: 1f) * (1f + (style.scale - 1f) * progress)
        pose.rotateDeg = base?.rotateDeg ?: 0f
        pose.opacity = base?.opacity ?: 1f
        pose.heightOverride = base?.heightOverride ?: Float.NaN
        return pose
    }
}
