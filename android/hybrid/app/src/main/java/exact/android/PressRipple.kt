package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.os.SystemClock
import android.view.ViewConfiguration
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.roundToInt

/** Inside a scroller the indication waits for the tap timeout or the lift. */
internal class PressRipple(
    private val view: ExactCanvasView,
    private val scene: SceneState,
    private val density: Float,
) : PressMotion() {
    private var nodeId = 0
    private var generation = 0
    private var session = 0
    private var mount = 0L
    private var root = 0
    private val path = Path()
    private val rect = RectF()
    private val radii = FloatArray(8)
    private var hasRadius = false
    private var touchX = 0f
    private var touchY = 0f
    private val branch = HashSet<Int>()
    private var painted = false
    private var colour = 0
    private var wave: MaterialRipple? = null
    private val begin = Runnable { start() }
    private var waiting = false

    val isActive: Boolean
        get() = waiting || wave != null

    fun live(): Boolean = valid(releasedRipple = false)

    // Opening a drawer can make the moving page inert while the tap wave fades.
    private fun canPaint() = valid(wave?.released == true && (!CANVAS_PRESS || !feedbackActive))

    private fun valid(releasedRipple: Boolean): Boolean {
        val node = scene.nodes[nodeId] ?: return false
        if (CANVAS_PRESS && !ownsMount(node)) return false
        return view.isAnnouncementSurfaceActive() && session == scene.generation && root == view.renderRootOverride && mount == node.mountedAt &&
            node.isPressable && !node.isDisabled && !node.isPointerNone &&
            isCanvasTargetLive(scene, nodeId, generation, root, releasedRipple = releasedRipple)
    }

    fun reconcile() {
        if (!isActive) return
        if (!canPaint()) return view.cancelActivePress()
        trackBranch()
        if (CANVAS_PRESS) syncFeedback(view, scene, scene.nodes.getValue(nodeId), wave?.released == false)
    }

    fun press(node: SceneNode, hit: CanvasHitResult, content: Int) {
        if (CANVAS_PRESS) capturePress(node)
        nodeId = node.id
        generation = node.generation
        session = scene.generation
        mount = node.mountedAt
        root = view.renderRootOverride
        touchX = (hit.pressableTouchX - hit.pressableX) * density
        touchY = (hit.pressableTouchY - hit.pressableY) * density
        trackBranch()
        colour = content
        if (hit.scrollId != 0) {
            waiting = true
            view.postDelayed(begin, ViewConfiguration.getTapTimeout().toLong())
        } else {
            start()
        }
    }

    // Never cache a transient ripple in this row or one of its parents.
    private fun trackBranch() {
        branch.clear()
        var id = nodeId
        while (id != 0 && branch.size < MAX_SCENE_DEPTH && branch.add(id)) {
            if (id == root) break
            id = scene.nodes[id]?.parentId ?: break
        }
    }

    fun bypassCache(id: Int) = isActive && id in branch

    fun beginFrame() {
        painted = false
        if (isActive && !canPaint()) view.cancelActivePress()
    }

    // A culled or fully transparent branch must still finish its release.
    fun endFrame() {
        if (!painted && isActive) draw(null)
    }

    fun drawLocal(canvas: Canvas, node: SceneNode, width: Float, height: Float) {
        if (node.id != nodeId || wave == null) return
        painted = true
        rect.set(0f, 0f, width, height)
        hasRadius = false
        fun radius(index: Int, value: Float) {
            val px = (value * density).coerceAtLeast(0f)
            if (px > 0f) hasRadius = true
            radii[index] = px
            radii[index + 1] = px
        }
        radius(0, node.radiusTL)
        radius(2, node.radiusTR)
        radius(4, node.radiusBR)
        radius(6, node.radiusBL)
        draw(canvas)
    }

    /** The finger lifted on the node: the wave finishes spreading, then fades. */
    fun release() {
        val startedNow = waiting
        if (waiting) start()
        val active = wave ?: return
        if (active.released) return
        active.release(SystemClock.uptimeMillis())
        if (CANVAS_PRESS) releaseFeedback()
        if (!startedNow) view.postInvalidateOnAnimation()
    }

    /** The press became a scroll or a gesture, or the node went away: no wave. */
    fun cancel() {
        if (CANVAS_PRESS) {
            capturePress(null)
            cancelFeedback()
        }
        nodeId = 0
        if (waiting) view.removeCallbacks(begin)
        waiting = false
        if (wave != null) view.invalidate()
        wave = null
    }

    private fun start() {
        view.removeCallbacks(begin)
        waiting = false
        if (!live()) return view.cancelActivePress()
        if (CANVAS_PRESS) startFeedback(view, scene, scene.nodes.getValue(nodeId))
        wave = MaterialRipple(SystemClock.uptimeMillis(), touchX, touchY, colour, density, CANVAS_PRESS && feedbackActive)
        view.postInvalidateOnAnimation()
    }

    private fun draw(canvas: Canvas?) {
        val active = wave ?: return
        val recording = ExactPredictiveBack.ENABLED && view.recordingPage
        if (recording && (!active.released || !live())) return
        val still = !android.animation.ValueAnimator.areAnimatorsEnabled()
        val progress = active.frame(SystemClock.uptimeMillis(), still, CANVAS_PRESS && feedbackActive) ?: return
        if (progress >= 1f) {
            if (CANVAS_PRESS) capturePress(null)
            wave = null
            return
        }
        if (!recording && (progress < 0.5f || active.released)) view.postInvalidateOnAnimation()
        if (canvas == null || rect.isEmpty) return
        val save = canvas.save()
        if (hasRadius) {
            path.rewind()
            path.addRoundRect(rect, radii, Path.Direction.CW)
            canvas.clipPath(path)
        } else {
            canvas.clipRect(rect)
        }
        if (recording) view.recordPageRipple(canvas, active, rect.width(), rect.height())
        else active.draw(canvas, rect.width(), rect.height(), progress)
        canvas.restoreToCount(save)
    }
}

/**
 * Android's RippleAnimationSession advances to half progress while held.
 * RippleShader softens the outer half of the wave and continues expanding
 * during the exit. The touch and start time stay local to this press.
 */
internal class MaterialRipple(
    val startMs: Long,
    val touchX: Float,
    val touchY: Float,
    val ink: Int,
    val density: Float,
    private var authored: Boolean = false,
) {
    var releaseMs = Long.MAX_VALUE
        private set
    val released get() = releaseMs != Long.MAX_VALUE

    fun release(now: Long) {
        if (!released) releaseMs = now
    }

    // An authored press owns its feedback until the spring settles. A late
    // frame must never reveal a default wave underneath the released style.
    fun frame(now: Long, still: Boolean, feedbackActive: Boolean): Float? {
        if (feedbackActive) authored = true
        if (authored) return if (released && !feedbackActive) 1f else null
        return progress(now, still)
    }

    fun progress(now: Long, still: Boolean = false): Float {
        if (still) return if (released) 1f else 0.5f
        val entered = startMs + 450L
        if (now <= startMs) return 0f
        if (now < entered) {
            // Solve the monotone x of FAST_OUT_SLOW_IN, cubic-bezier(.4, 0, .2, 1).
            val x = (now - startMs) / 450f
            var lo = 0f
            var hi = 1f
            repeat(18) {
                val s = (lo + hi) * 0.5f
                val u = 1f - s
                if (1.2f * u * u * s + 0.6f * u * s * s + s * s * s < x) lo = s else hi = s
            }
            val t = (lo + hi) * 0.5f
            return 0.5f * t * t * (3f - 2f * t)
        }
        val exit = max(entered, releaseMs)
        if (now <= exit) return 0.5f
        return 0.5f + 0.5f * ((now - exit) / 375f).coerceAtMost(1f)
    }

    fun alpha(p: Float) = minOf(p / 0.13f, 1f, (1f - p) / 0.6f)
    fun centre(at: Float, size: Float, p: Float) = at + (size * 0.5f - at) * minOf(2f * p, 1f)
    fun reach(width: Float, height: Float, p: Float) =
        1.5f * 2.3f * (hypot(width, height) * 0.5f + 10f * density) * p

    // 1 - smoothstep(.5r, 1.5r, distance), sampled at six equal intervals.
    fun colours() = IntArray(7) { i ->
        val t = i / 6f
        val opacity = (ink ushr 24) * 0.1f * (1f - t * t * (3f - 2f * t))
        (opacity.roundToInt() shl 24) or (ink and 0x00ffffff)
    }

    fun stops() = FloatArray(7) { (it + 3) / 9f }

    private var brush: Paint? = null

    fun draw(canvas: Canvas, width: Float, height: Float, p: Float) {
        val radius = reach(width, height, p)
        if (radius <= 0f || p >= 1f) return
        val save = canvas.save()
        canvas.translate(centre(touchX, width, p), centre(touchY, height, p))
        canvas.scale(radius, radius)
        drawUnit(canvas, alpha(p))
        canvas.restoreToCount(save)
    }

    fun drawUnit(canvas: Canvas, opacity: Float) {
        val paint = brush ?: Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = RadialGradient(0f, 0f, 1f, colours(), stops(), Shader.TileMode.CLAMP)
        }.also { brush = it }
        paint.alpha = (255f * opacity).roundToInt()
        canvas.drawCircle(0f, 0f, 1f, paint)
    }
}
