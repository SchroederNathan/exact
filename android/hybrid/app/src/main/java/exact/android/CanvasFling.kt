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
    private var glideAcross = false

    private fun watchGlide(node: SceneNode, carry: Boolean) {
        glideFrom = node.reportOffset
        glideAcross = node.reportsScrollX
        glideMoved = carry
    }

    // Scene publication can clamp the owner before any animation sample moves it.
    private fun glideChanged(node: SceneNode) =
        glideAcross == node.reportsScrollX && (glideMoved || node.reportOffset != glideFrom)
    private val root get() = view.renderRootOverride
    var owner = 0
        private set
    private var token: Any? = null
    // Carry the initiating hit past finger-up so placement settles the same mount.
    private var gesture: CanvasHitResult? = null
    private val landing get() = if (LIST_REVEALS) gesture?.landing else null
    private fun SceneNode.placed() = LIST_PLACEMENT && !reportsScrollX && scene.placements.owns(this)
    val running get() = owner != 0
    fun owns(id: Int) = owner == id

    private fun live(): SceneNode? {
        val node = scene.nodes[owner] ?: return null
        if (node.inputToken !== token) return null
        if (scene.canReplayScroll(node, root)) return node
        // A previous report can finish after this same mount becomes visible again.
        reports.discard(owner)
        return null
    }

    private fun begin(node: SceneNode) {
        owner = node.id
        token = node.inputIdentity()
        view.postOnAnimation(this)
    }

    fun release(
        node: SceneNode, across: Boolean, velocity: Float, minVelocity: Int, hit: CanvasHitResult?,
    ): Boolean {
        if (!scene.canReplayScroll(node, root)) return false
        if (!scroller.releaseScroll(scene, node, across, velocity, minVelocity, density, travel)) return false
        if (LIST_PLACEMENT && !across) gesture = hit
        view.reportVelocity(velocity)
        begin(node)
        return true
    }

    fun stop(report: Boolean = true) {
        if (!running) return
        // A replacement can already have queued an offset under the same numeric ID.
        if (LIST_REVEALS && landing != null && gesture?.owns(scene.nodes[owner]) == true) {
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
        if (cur != null) {
            val pending = reports.pendingFor(cur)
            if (pending || cur.reportOffset < cur.quietLo || cur.reportOffset > cur.quietHi) {
                reports.offer(cur, force = pending)
            }
        }
    }

    fun interruptReveal(id: Int, moving: Boolean) {
        if (!owns(id)) return
        stop(report = !moving)
        if (!moving) reports.flush()
    }

    fun interruptWrites() {
        if (running) scene.interruptScroll(owner, travel.horizontal, landing != null, ::stop)
    }

    fun reconcile() {
        if (!running) return
        val node = live() ?: return stop()
        val end = landing ?: return
        if (end() == null) return stop()
        if (node.reportsScrollX != glideAcross) watchGlide(node, carry = false)
    }

    fun revealRows(buf: ByteBuffer, fingerDown: Boolean, drag: Int) {
        if (!LIST_REVEALS) return
        scene.revealRows(buf, fingerDown, drag, { reports.offer(it, true) }, owner, { stop() }, root) { node, x, y, end ->
            // Only a move on the observed axis replaces the interrupted glide's last sample.
            val replaces = node.changesReportOffset(x, y)
            // A finger can stop the replacement before its first animation frame.
            val carry = replaces && (reports.pendingFor(node) ||
                owner == node.id && landing != null && gesture?.live(scene, node.id, root) == true && glideChanged(node))
            if (replaces) reports.discard(node.id)
            stop(report = owner != node.id || !replaces)
            if (end == null || !ValueAnimator.areAnimatorsEnabled()) {
                view.applyScroll(node, ExactCanvasView.ScrollStepResult(x, y), force = true)
            } else {
                val fromY = node.scrollY
                val vertical = node.placed() && fromY != y
                gesture = CanvasHitResult(rootOverride = root).apply {
                    trackScroll(node, end)
                    if (LIST_PLACEMENT && vertical) scene.placements.begin(scene, node.id, this)
                }
                watchGlide(node, carry)
                view.startListScroll(scroller, node, x, y, density)
                if (node.reportOffset != glideFrom) glideMoved = true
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
        var answered = false
        if (target != null && scroller.isFinished) {
            answered = scene.landRow(node, gesture, target() ?: return finish())
        } else if (target != null) {
            fun sample(start: Int, finish: Int, at: Int, old: Float, maximum: Float) =
                (if (start == finish) old else at / density).coerceIn(0f, maximum)
            node.scrollX = sample(scroller.startX, scroller.finalX, scroller.currX, oldX, node.maxScrollX)
            node.scrollY = sample(scroller.startY, scroller.finalY, scroller.currY, oldY, node.maxScrollY)
        } else if (travel.advance(node, scroller.currX, scroller.currY, density)) {
            scroller.forceFinished(true)
        }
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
