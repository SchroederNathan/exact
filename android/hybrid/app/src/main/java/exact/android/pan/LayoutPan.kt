package exact.android

import android.view.MotionEvent
import android.view.VelocityTracker
import kotlin.math.abs

internal const val LAYOUT_PANS = true

internal class PanTarget(node: SceneNode, val policy: Int, val scrollCount: Int) {
    val id = node.id
    private val generation = node.generation
    private val mountedAt = node.mountedAt

    fun mounted(scene: SceneState, root: Int): Boolean {
        val node = scene.nodes[id] ?: return false
        val listeners = (node.motion?.policy ?: 0) and 28
        return node.mountedAt == mountedAt && listeners == (policy and 28) &&
            isCanvasTargetLiveInScene(scene, id, generation, root, captured = true)
    }

    fun enabled(scene: SceneState): Boolean {
        val node = scene.nodes[id] ?: return false
        return node.motion?.policy == policy && !node.isDisabled && !node.isPointerNone
    }

    fun live(scene: SceneState, root: Int) =
        enabled(scene) && scene.nodes[id]?.mountedAt == mountedAt && isCanvasTargetLiveInScene(scene, id, generation, root)
}

internal abstract class CanvasHitState {
    internal var pans: ArrayList<PanTarget>? = null
        private set
    val hasPan get() = !pans.isNullOrEmpty()

    fun includePan(node: SceneNode, scrollCount: Int) {
        val policy = node.motion?.policy ?: 0
        if (policy and 4 != 0 && !node.isDisabled && !node.isPointerNone) {
            val targets = pans ?: ArrayList<PanTarget>(1).also { pans = it }
            targets.add(PanTarget(node, policy, scrollCount))
        }
    }

    fun discardPans() { pans = null }

    fun refreshPans(scene: SceneState, root: Int) {
        pans?.removeAll { !it.live(scene, root) }
    }
}

internal fun CanvasHitResult.choosePan(scene: SceneState, root: Int, dx: Float, dy: Float): PanTarget? {
    if (!dx.isFinite() || !dy.isFinite() || (dx == 0f && dy == 0f)) return null
    val x = abs(dx)
    val y = abs(dy)
    val axis = if (x >= y) ExactCanvasView.SCROLL_AXIS_X else ExactCanvasView.SCROLL_AXIS_Y
    return pans?.firstOrNull { target ->
        if (!target.live(scene, root)) return@firstOrNull false
        val touch = target.policy and 3
        if (touch == 1) return@firstOrNull true
        if ((touch == 2 && y <= x) || (touch == 3 && x <= y)) return@firstOrNull false
        // A policy on a pane cannot steal an axis already owned by a nested scroll view.
        (0 until target.scrollCount).none { index ->
            val node = scrollerAt(index, scene, axis) ?: return@none false
            when {
                touch != 0 && node.id == target.id -> false
                x >= y -> node.canScrollX
                else -> node.canScrollY && (touch != 0 || dy < 0f || node.scrollY > 0.5f)
            }
        }
    }
}

internal fun hasLayoutPan(scene: SceneState, nodeId: Int, root: Int, dx: Float, dy: Float): Boolean {
    val hit = CanvasHitResult()
    var id = nodeId
    for (depth in 0 until MAX_SCENE_DEPTH) {
        val node = scene.nodes[id] ?: return false
        hit.include(node)
        if (id == root || node.parentId == 0 || node.isDialogRoot) break
        id = node.parentId
    }
    return hit.choosePan(scene, root, dx, dy) != null
}

// NativeEvent tags from scene/tables/scene.json.
private const val PAN = 29
private const val PAN_RELEASE = 16
private const val PAN_CANCEL = 37

// Use the canvas origin at touch-down even when a resizing sheet moves its window.
internal class LayoutPan(
    private val target: PanTarget,
    private val scene: SceneState,
    private val root: Int,
    private val density: Float,
    private var lastX: Float,
    private var lastY: Float,
    private val send: (Int, Int, String) -> Unit,
) {
    private val document = scene.generation
    private var ended = false

    fun refresh(currentRoot: Int = root) {
        if (ended) return
        if (currentRoot != root || document != scene.generation || !target.mounted(scene, root)) {
            ended = true
        } else if (!target.enabled(scene) || scene.isHiddenByCoverOrInert(target.id, root)) {
            finish(true, 0f, 0f)
        }
    }

    fun move(x: Float, y: Float) {
        refresh()
        if (ended || (x == lastX && y == lastY)) return
        val dx = (x - lastX) / density
        val dy = (y - lastY) / density
        if (!dx.isFinite() || !dy.isFinite()) return cancel()
        lastX = x
        lastY = y
        send(target.id, PAN, "$dx,$dy")
    }

    fun release(x: Float, y: Float, vx: Float, vy: Float) {
        move(x, y)
        finish(!vx.isFinite() || !vy.isFinite(), vx, vy)
    }

    fun cancel() {
        refresh()
        finish(true, 0f, 0f)
    }

    private fun finish(cancelled: Boolean, vx: Float, vy: Float) {
        if (ended) return
        ended = true
        if (cancelled && target.policy and 16 != 0) {
            send(target.id, PAN_CANCEL, "")
        } else {
            // The owner must retire the contact even without a release listener.
            send(target.id, PAN_RELEASE, if (cancelled) "0,0" else "${vx / density},${vy / density}")
        }
    }
}

abstract class CanvasGestureState internal constructor() {
    private var left = 0f
    private var top = 0f
    internal fun rememberPanOrigin(event: MotionEvent) {
        left = event.rawX - event.x
        top = event.rawY - event.y
    }
    internal fun panX(event: MotionEvent) = event.rawX - left
    internal fun panY(event: MotionEvent) = event.rawY - top

    internal fun addPanSample(tracker: VelocityTracker, event: MotionEvent) {
        val x = panX(event)
        val y = panY(event)
        if (x == event.x && y == event.y) return tracker.addMovement(event)
        val moved = MotionEvent.obtain(event)
        try {
            moved.setLocation(x, y)
            tracker.addMovement(moved)
        } finally {
            moved.recycle()
        }
    }

    internal var layoutPan: LayoutPan? = null
    internal val hasActivePan get() = layoutPan != null
}

internal inline fun GestureController.beginLayoutPan(
    hit: CanvasHitResult?, event: MotionEvent, downX: Float, downY: Float, cancelPending: () -> Unit,
): Boolean {
    if (hit == null || !hit.hasPan || event.pointerCount != 1) return false
    val target = hit.choosePan(scene, canvasRoot, panX(event) - downX, panY(event) - downY) ?: return false
    cancelPending()
    val pan = LayoutPan(target, scene, canvasRoot, density, downX, downY, onCommit)
    layoutPan = pan
    pan.move(panX(event), panY(event))
    return true
}

internal fun GestureController.refreshLayoutPans(hit: CanvasHitResult?) {
    hit?.refreshPans(scene, canvasRoot)
    layoutPan?.refresh(canvasRoot)
}

internal fun GestureController.cancelLayoutPan(hit: CanvasHitResult? = null) {
    hit?.discardPans()
    layoutPan?.cancel()
    layoutPan = null
}

internal fun GestureController.continueLayoutPan(event: MotionEvent, velocity: VelocityTracker?): Boolean {
    val pan = layoutPan ?: return false
    when (event.actionMasked) {
        MotionEvent.ACTION_MOVE -> pan.move(panX(event), panY(event))
        MotionEvent.ACTION_UP -> {
            layoutPan = null
            velocity?.computeCurrentVelocity(1000)
            pan.release(panX(event), panY(event), velocity?.xVelocity ?: 0f, velocity?.yVelocity ?: 0f)
        }
        // Keep consuming the contact until its last pointer lifts.
        MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> pan.cancel()
        else -> cancelLayoutPan()
    }
    return true
}
