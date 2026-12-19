package exact.android

import android.animation.ValueAnimator
import android.widget.OverScroller
import java.nio.ByteBuffer

/** A canvas has one scroller. A swipe advances by physical deltas, while a list
 * glide follows the measured destination of a row on its final frame. */
internal class CanvasFling(
    private val view: ExactCanvasView,
    private val density: Float,
    private val reports: CanvasScrollReports,
) : Runnable {
    private val scene = view.scene
    private val scroller = OverScroller(view.context)
    private val travel = CanvasFlingTravel()
    private val root get() = view.renderRootOverride
    private var owner = 0
    private var token: Any? = null
    // Carry the initiating hit past finger-up so placement settles the same mount.
    private var gesture: CanvasHitResult? = null
    private val gliding get() = LIST_REVEALS && gesture?.landing != null
    val running get() = owner != 0
    fun owns(id: Int) = owner == id

    private fun live(): SceneNode? = scene.nodes[owner]?.takeIf {
        it.inputToken === token && it.isScrollable && isCanvasTargetLive(scene, it.id, it.generation, root)
    }

    private fun begin(node: SceneNode) {
        owner = node.id
        token = node.inputIdentity()
        view.postOnAnimation(this)
    }

    fun release(
        node: SceneNode, across: Boolean, velocity: Float, minVelocity: Int, hit: CanvasHitResult?,
    ): Boolean {
        if (!scroller.releaseScroll(scene, node, across, velocity, minVelocity, density, travel)) return false
        if (LIST_PLACEMENT && !across) gesture = hit
        view.reportVelocity(velocity)
        begin(node)
        return true
    }

    fun stop(report: Boolean = true) {
        if (!running) return
        if (LIST_REVEALS && gliding) {
            val node = scene.glideOwner(gesture, owner, root)
            if (report && node != null) reports.offer(node, force = true) else reports.discard(owner)
        } else if (LIST_PLACEMENT) {
            scene.placements.rest(scene, owner, gesture)
        }
        gesture = null
        owner = 0
        token = null
        scroller.abortAnimation()
        view.removeCallbacks(this)
        view.reportVelocity(0f)
    }

    fun onDown() {
        if (!running) return
        val cur = if (gliding) null else live()?.takeUnless {
            // stop() already settles a vertical placement. Offering it again begins a new epoch.
            LIST_PLACEMENT && !it.reportsScrollX && scene.placements.owns(it)
        }
        stop()
        if (cur != null && (cur.reportOffset < cur.quietLo || cur.reportOffset > cur.quietHi)) {
            reports.offer(cur, force = false)
        }
    }

    fun interruptWrites() {
        if (running) scene.interruptScroll(owner, travel.horizontal, gliding, ::stop)
    }

    fun reconcile() {
        if (!running) return
        val landing = if (LIST_REVEALS) gesture?.landing else null
        if (live() == null || (landing != null && landing() == null)) stop()
    }

    fun revealRows(buf: ByteBuffer, fingerDown: Boolean, drag: Int) {
        if (!LIST_REVEALS) return
        scene.revealRows(buf, fingerDown, drag, { reports.offer(it, true) }, owner, { stop() }, root) { node, x, y, end ->
            reports.discard(node.id)
            stop(report = owner != node.id)
            if (end == null || !ValueAnimator.areAnimatorsEnabled()) {
                view.applyScroll(node, ExactCanvasView.ScrollStepResult(x, y), force = true)
            } else {
                gesture = CanvasHitResult().apply { trackScroll(node, end) }
                view.startListScroll(scroller, node, x, y, density)
                begin(node)
            }
        }
    }

    override fun run() {
        if (!running) return
        val node = live()
        if (node == null || !scroller.computeScrollOffset()) {
            stop()
            reports.flush()
            view.invalidate()
            return
        }
        val oldX = node.scrollX
        val oldY = node.scrollY
        val landing = if (LIST_REVEALS) gesture?.landing else null
        if (landing != null) {
            val end = if (scroller.isFinished) landing() ?: return stop() else null
            node.scrollX = end?.first ?: (scroller.currX / density).coerceIn(0f, node.maxScrollX)
            node.scrollY = end?.second ?: (scroller.currY / density).coerceIn(0f, node.maxScrollY)
        } else if (travel.advance(node, scroller.currX, scroller.currY, density)) {
            scroller.forceFinished(true)
        }
        if (oldX != node.scrollX || oldY != node.scrollY) {
            view.scrolledLocally(node)
            view.reportVelocity(scroller.currVelocity)
            val report = if (node.reportsScrollX) oldX != node.scrollX else oldY != node.scrollY
            if (report && landing == null) reports.offer(node, force = false)
        }
        if (scroller.isFinished) {
            stop()
            reports.flush()
        } else {
            view.postOnAnimation(this)
        }
        view.invalidate()
    }
}
