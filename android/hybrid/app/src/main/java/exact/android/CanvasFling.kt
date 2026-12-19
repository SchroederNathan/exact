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
    private var glideMoved = false
    private var glideFrom = 0f
    // Scene publication can clamp the owner before any animation sample moves it.
    private fun glideChanged(node: SceneNode) = glideMoved || node.reportOffset != glideFrom
    private val root get() = view.renderRootOverride
    private var owner = 0
    private var token: Any? = null
    // Carry the initiating hit past finger-up so placement settles the same mount.
    private var gesture: CanvasHitResult? = null
    private val landing get() = if (LIST_REVEALS) gesture?.landing else null
    private fun SceneNode.placed() = LIST_PLACEMENT && !reportsScrollX && scene.placements.owns(this)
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
        if (LIST_REVEALS && landing != null) {
            val node = scene.glideOwner(gesture, owner, root)
            if (!report || node == null || node.placed()) reports.discard(owner)
            else if (glideChanged(node)) reports.offer(node, force = true)
        }
        if (LIST_PLACEMENT) scene.placements.rest(scene, owner, gesture)
        gesture = null
        owner = 0
        token = null
        scroller.abortAnimation()
        view.removeCallbacks(this)
        view.reportVelocity(0f)
    }

    fun onDown() {
        // stop() already settles a vertical placement. Offering it again begins a new epoch.
        val cur = if (running && landing == null) live()?.takeUnless { it.placed() } else null
        stop()
        if (cur != null && (cur.reportOffset < cur.quietLo || cur.reportOffset > cur.quietHi)) {
            reports.offer(cur, force = false)
        }
    }

    fun interruptWrites() {
        if (running) scene.interruptScroll(owner, travel.horizontal, landing != null, ::stop)
    }

    fun reconcile() {
        val end = landing
        if (running && (live() == null || end != null && end() == null)) stop()
    }

    fun revealRows(buf: ByteBuffer, fingerDown: Boolean, drag: Int) {
        if (!LIST_REVEALS) return
        scene.revealRows(buf, fingerDown, drag, { reports.offer(it, true) }, owner, { stop() }, root) { node, x, y, end ->
            // Only a move on the observed axis replaces the interrupted glide's last sample.
            val replaces = node.changesReportOffset(x, y)
            // A finger can stop the replacement before its first animation frame.
            val carry = replaces && (reports.pendingFor(node) ||
                owner == node.id && landing != null && gesture?.live(scene, node.id) == true && glideChanged(node))
            if (replaces) reports.discard(node.id)
            stop(report = owner != node.id || !replaces)
            if (end == null || !ValueAnimator.areAnimatorsEnabled()) {
                view.applyScroll(node, ExactCanvasView.ScrollStepResult(x, y), force = true)
            } else {
                val fromY = node.scrollY
                val vertical = node.placed() && fromY != y
                gesture = CanvasHitResult().apply {
                    trackScroll(node, end)
                    if (LIST_PLACEMENT && vertical) scene.placements.begin(scene, node.id, this)
                }
                glideFrom = node.reportOffset
                view.startListScroll(scroller, node, x, y, density)
                glideMoved = carry || node.reportOffset != glideFrom
                if (vertical && fromY != node.scrollY) reports.offer(node, force = false)
                begin(node)
            }
        }
    }

    private fun finish() {
        stop()
        reports.flush()
        view.invalidate()
    }

    override fun run() {
        if (!running) return
        val node = live()
        if (node == null || !scroller.computeScrollOffset()) return finish()
        val oldX = node.scrollX
        val oldY = node.scrollY
        val target = landing
        val end = if (target != null && scroller.isFinished) target() ?: return finish() else null
        if (target != null) {
            fun sample(start: Int, finish: Int, at: Int, old: Float, maximum: Float) =
                (if (start == finish) old else at / density).coerceIn(0f, maximum)
            node.scrollX = end?.left ?: sample(scroller.startX, scroller.finalX, scroller.currX, oldX, node.maxScrollX)
            node.scrollY = end?.top ?: sample(scroller.startY, scroller.finalY, scroller.currY, oldY, node.maxScrollY)
        } else if (travel.advance(node, scroller.currX, scroller.currY, density)) {
            scroller.forceFinished(true)
        }
        // Only a successful final measurement can already include a deferred correction.
        val answered = LIST_PLACEMENT && end != null && node.placed() &&
            scene.placements.acknowledgeLanding(scene, node, gesture, end)
        if (oldX != node.scrollX || oldY != node.scrollY) {
            val report = node.changesReportOffset(oldX, oldY)
            if (target != null && report) glideMoved = true
            view.scrolledLocally(node)
            view.reportVelocity(scroller.currVelocity)
            if (report && !answered && (target == null || node.placed())) reports.offer(node, force = false)
        }
        if (scroller.isFinished) return finish()
        view.postOnAnimation(this)
        view.invalidate()
    }
}
