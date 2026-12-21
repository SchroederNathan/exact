package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RenderNode
import android.view.MotionEvent
import android.view.VelocityTracker
import android.widget.EdgeEffect
import android.widget.OverScroller
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

internal typealias NativeViewPreLayerPunch = (
    Canvas,
    SceneNode,
    Float,
    Float,
    Float,
    Float,
    Int,
    (Int) -> GestureController.TransformState?,
    (Canvas, SceneNode, Float, Float) -> Unit,
) -> Unit

internal fun isCanvasTargetLive(
    scene: SceneState,
    nodeId: Int,
    generation: Int,
    rootOverride: Int = 0,
    captured: Boolean = false,
    releasedRipple: Boolean = false,
): Boolean {
    if (nodeId == 0) return false
    var node = scene.nodes[nodeId] ?: return false
    if (node.generation != generation || (!captured && !releasedRipple && node.inert)) return false
    val maxSteps = scene.nodes.size
    var steps = 0
    while (steps <= maxSteps) {
        val allowDialogRoot = rootOverride != 0 && node.id == rootOverride
        if (node.isDialogRoot && !allowDialogRoot) return false
        if (!captured && (node.isCovered || node.unpressedOpacity <= 0f)) return false
        if (allowDialogRoot) return true
        val pid = node.parentId
        if (pid == 0) return rootOverride == 0 && node.id in scene.roots
        if (pid == node.id) return false
        node = scene.nodes[pid] ?: return false
        steps++
    }
    return false
}

// On the first accepted move, only travel beyond touch slop belongs to the
// scroller. Measuring from DOWN keeps it independent of intermediate samples.
// A diagonal crossing may still be inside the threshold on the chosen axis.
internal fun canvasScrollDelta(current: Float, previous: Float, down: Float, slopPx: Int, starting: Boolean): Float {
    if (!starting) return current - previous
    val distance = current - down
    val slop = slopPx.toFloat()
    return distance - distance.coerceIn(-slop, slop)
}

// OverScroller tracks integer travel from release. Apply each delta to the
// live offset so a fractional origin and either edge survive layout changes.
internal class CanvasFlingTravel {
    var horizontal = false
        private set
    private var appliedPx = 0

    fun start(horizontal: Boolean, speed: Float, originPx: Int = 0): Int {
        this.horizontal = horizontal
        appliedPx = originPx
        return speed.toInt()
    }

    // Stop only when the current scrollport could not take the full step.
    fun advance(node: SceneNode, xPx: Int, yPx: Int, density: Float): Boolean {
        val at = if (horizontal) xPx else yPx
        if (at == appliedPx) return false
        val delta = at - appliedPx
        appliedPx = at
        val offset = if (horizontal) node.scrollX else node.scrollY
        val end = if (horizontal) node.maxScrollX else node.maxScrollY
        val next = offset + delta / density
        val clamped = next.coerceIn(0f, end)
        if (horizontal) node.scrollX = clamped else node.scrollY = clamped
        return clamped != next
    }
}

// Android can split fingers between the canvas (origin 0) and native children.
// Only the stream whose DOWN was accepted may move or finish the contact.
internal inline fun routeCanvasTouch(
    owner: Int,
    origin: Int,
    action: Int,
    setOwner: (Int) -> Unit,
    dispatch: () -> Boolean,
): Boolean {
    if (owner != origin && (owner != -1 || action != MotionEvent.ACTION_DOWN)) return false
    val handled = dispatch()
    when (action) {
        MotionEvent.ACTION_DOWN -> setOwner(if (handled) origin else -1)
        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> setOwner(-1)
    }
    return handled
}

internal inline fun MotionEvent.dispatchCancel(dispatch: (MotionEvent) -> Unit) {
    val cancel = MotionEvent.obtain(this)
    try {
        cancel.action = MotionEvent.ACTION_CANCEL
        dispatch(cancel)
    } finally {
        cancel.recycle()
    }
}

abstract class CanvasTouchOrigin internal constructor() {
    private var left = 0f
    private var top = 0f

    // Use the canvas origin at touch-down even when a resizing sheet moves its window.
    internal fun rememberTouchOrigin(event: MotionEvent) {
        left = event.rawX - event.x
        top = event.rawY - event.y
    }
    internal fun reservesDrag(kind: Int, event: MotionEvent, downX: Float, downY: Float) =
        kind == PHOTO_HANDLE || abs(touchY(event) - downY) >= abs(touchX(event) - downX)
    internal fun touchX(event: MotionEvent, index: Int = 0) = event.getRawX(index) - left
    internal fun touchY(event: MotionEvent, index: Int = 0) = event.getRawY(index) - top

    internal fun addTouchSample(tracker: VelocityTracker, event: MotionEvent, x: Float, y: Float) {
        if (x == event.x && y == event.y) return tracker.addMovement(event)
        val moved = MotionEvent.obtain(event)
        try {
            moved.setLocation(x, y)
            tracker.addMovement(moved)
        } finally {
            moved.recycle()
        }
    }
}

internal fun horizontalDrag(dx: Float, dy: Float) = abs(dx) > abs(dy)

internal fun pickCanvasScrollAxisLock(
    scene: SceneState,
    scrollChain: IntArray,
    fallbackScrollId: Int,
    totalDxPx: Float,
    totalDyPx: Float,
): ExactCanvasView.ScrollAxisLock {
    val preferHorizontal = horizontalDrag(totalDxPx, totalDyPx)
    if (preferHorizontal) {
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollX) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_X)
        }
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollY) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_Y)
        }
    } else {
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollY) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_Y)
        }
        if (CANVAS_REFRESH) for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canPull) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_Y)
        }
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollX) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_X)
        }
    }
    val fallback = scene.nodes[fallbackScrollId]
    if (fallback != null && fallback.isScrollable) {
        if (fallback.canScrollX && (!fallback.canScrollY || preferHorizontal)) {
            return ExactCanvasView.ScrollAxisLock(fallbackScrollId, ExactCanvasView.SCROLL_AXIS_X)
        }
        if (fallback.canScrollY) {
            return ExactCanvasView.ScrollAxisLock(fallbackScrollId, ExactCanvasView.SCROLL_AXIS_Y)
        }
        val axis = if (preferHorizontal) {
            ExactCanvasView.SCROLL_AXIS_X
        } else {
            ExactCanvasView.SCROLL_AXIS_Y
        }
        return ExactCanvasView.ScrollAxisLock(fallbackScrollId, axis)
    }
    return ExactCanvasView.ScrollAxisLock(0, ExactCanvasView.SCROLL_AXIS_NONE)
}

// Forward and backward prefer a vertical page. A directional request never switches axes.
internal fun computeCanvasAccessibilityScrollAxis(node: SceneNode, forward: Boolean, axis: Int): Int {
    if (axis != ExactCanvasView.SCROLL_AXIS_X && node.canScrollY) {
        val remaining = if (forward) node.maxScrollY - node.scrollY else node.scrollY
        if (remaining > 0.5f) return ExactCanvasView.SCROLL_AXIS_Y
    }
    if (axis != ExactCanvasView.SCROLL_AXIS_Y && node.canScrollX) {
        val remaining = if (forward) node.maxScrollX - node.scrollX else node.scrollX
        if (remaining > 0.5f) return ExactCanvasView.SCROLL_AXIS_X
    }
    return ExactCanvasView.SCROLL_AXIS_NONE
}

internal fun computeCanvasAccessibilityScrollStep(
    node: SceneNode,
    forward: Boolean,
    axis: Int = ExactCanvasView.SCROLL_AXIS_NONE,
): ExactCanvasView.ScrollStepResult? {
    val direction = if (forward) 1f else -1f
    return when (computeCanvasAccessibilityScrollAxis(node, forward, axis)) {
        ExactCanvasView.SCROLL_AXIS_Y -> {
            val page = (node.shownHeight * 0.8f).coerceAtLeast(1f)
            ExactCanvasView.ScrollStepResult(
                node.scrollX,
                (node.scrollY + direction * page).coerceIn(0f, node.maxScrollY),
            )
        }
        ExactCanvasView.SCROLL_AXIS_X -> {
            val page = (node.shownWidth * 0.8f).coerceAtLeast(1f)
            ExactCanvasView.ScrollStepResult(
                (node.scrollX + direction * page).coerceIn(0f, node.maxScrollX),
                node.scrollY,
            )
        }
        else -> null
    }
}

/**
 * Return whether `(x, y)` inside `[0, width] x [0, height]` falls outside any rounded corner arc
 * `(rTL, rTR, rBR, rBL)` in the same unit (px or dp). Shared by hit-testing, accessibility
 * rounded-box occlusion, and backdrop full-coverage checks.
 */
internal fun pointOutsideClosedRoundedCorners(
    x: Float,
    y: Float,
    width: Float,
    height: Float,
    rTL: Float,
    rTR: Float,
    rBR: Float,
    rBL: Float,
): Boolean {
    if (rTL > 0.5f && x < rTL && y < rTL) {
        val dx = rTL - x
        val dy = rTL - y
        if (dx * dx + dy * dy > rTL * rTL + 1e-3f) return true
    }
    if (rTR > 0.5f && x > width - rTR && y < rTR) {
        val dx = x - (width - rTR)
        val dy = rTR - y
        if (dx * dx + dy * dy > rTR * rTR + 1e-3f) return true
    }
    if (rBR > 0.5f && x > width - rBR && y > height - rBR) {
        val dx = x - (width - rBR)
        val dy = y - (height - rBR)
        if (dx * dx + dy * dy > rBR * rBR + 1e-3f) return true
    }
    if (rBL > 0.5f && x < rBL && y > height - rBL) {
        val dx = rBL - x
        val dy = y - (height - rBL)
        if (dx * dx + dy * dy > rBL * rBL + 1e-3f) return true
    }
    return false
}

/**
 * Return whether `(x, y)` lies outside a box `[0, width) x [0, height)` clipped by per-corner
 * circular radii `(rTL, rTR, rBR, rBL)` in the same unit (px or dp).
 */
internal fun pointOutsideRoundedRect(
    x: Float,
    y: Float,
    width: Float,
    height: Float,
    rTL: Float,
    rTR: Float,
    rBR: Float,
    rBL: Float,
): Boolean = x < 0f || x >= width || y < 0f || y >= height ||
    pointOutsideClosedRoundedCorners(x, y, width, height, rTL, rTR, rBR, rBL)

/** Shared rounded-corner boundary check for `KIND_NATIVE_VIEW` touch and Explore-by-Touch. */
internal fun pointInsideRoundedNativeNode(
    node: SceneNode,
    localX: Float,
    localY: Float,
    effH: Float,
): Boolean {
    val maxR = minOf(node.shownWidth, effH) * 0.5f
    val rTL = node.radiusTL.coerceIn(0f, maxR)
    val rTR = node.radiusTR.coerceIn(0f, maxR)
    val rBR = node.radiusBR.coerceIn(0f, maxR)
    val rBL = node.radiusBL.coerceIn(0f, maxR)
    if (maxOf(rTL, rTR, rBR, rBL) <= 0.5f) return true
    return localX >= 0f && localX <= node.shownWidth && localY >= 0f && localY <= effH &&
        !pointOutsideClosedRoundedCorners(localX, localY, node.shownWidth, effH, rTL, rTR, rBR, rBL)
}

// A stretch affects the RecordingCanvas's entire RenderNode, even across save/restore.
// Record just the moving content. The fixed background, refresh indicator and siblings
// stay on the parent. Never share a stretched display list with the row cache.
internal inline fun drawScrollViewport(
    canvas: Canvas,
    node: SceneNode,
    owner: Any?,
    w: Float,
    h: Float,
    stretch: Boolean,
    edges: Array<EdgeEffect>,
    underlay: () -> Boolean,
    overlay: () -> Unit,
    paint: (Canvas) -> Unit,
): Boolean {
    val active = owner != null && owner === node.inputToken && edges.any { !it.isFinished }
    if (!active || !stretch || !canvas.isHardwareAccelerated) {
        paint(canvas)
        overlay()
        return active && drawOverscrollEdges(canvas, w, h, edges)
    }
    // Native children sit behind ordered CLEARs. Their screen-space holes cannot
    // follow a stretched display list.
    if (w <= 0f || h <= 0f || underlay()) {
        edges.forEach { it.finish() }
        paint(canvas)
        overlay()
        return false
    }
    // View resets stretch before each recording. A standalone node has no public reset.
    val port = RenderNode("scroll")
    port.setPosition(0, 0, ceil(w).toInt(), ceil(h).toInt())
    val target = port.beginRecording(port.width, port.height)
    val more = try {
        paint(target)
        drawOverscrollEdges(target, w, h, edges)
    } finally {
        port.endRecording()
    }
    canvas.drawRenderNode(port)
    overlay()
    return more
}

internal fun drawOverscrollEdges(canvas: Canvas, w: Float, h: Float, edges: Array<EdgeEffect>): Boolean {
    var more = false
    for (side in edges.indices) {
        val edge = edges[side]
        if (edge.isFinished) continue
        val save = canvas.save()
        canvas.translate(if (side == 1 || side == 2) w else 0f, if (side >= 2) h else 0f)
        canvas.rotate(side * 90f)
        val across = side % 2 != 0
        edge.setSize((if (across) h else w).roundToInt(), (if (across) w else h).roundToInt())
        more = edge.draw(canvas) || more
        canvas.restoreToCount(save)
    }
    return more
}

internal inline fun isNodeOccludedByOpaqueChild(
    scene: SceneState,
    node: SceneNode,
    parentHasRadius: Boolean,
    pbOutId: Int,
    nativeViewsEnabled: Boolean,
    transformFor: (Int) -> GestureController.TransformState?,
): Boolean {
    if (parentHasRadius || node.isScrollable || node.children.isEmpty()) return false
    for (cid in node.children) {
        if (pbOutId != 0 && cid == pbOutId) continue
        val child = scene.nodes[cid] ?: continue
        if (child.isCovered || child.isDialogRoot || child.opacity < 0.999f || scene.transforms.hasTransform(child.id)) continue
        if (nativeViewsEnabled && child.kind == KIND_NATIVE_VIEW) continue
        if (EXACT_NATIVE_VIEWS_ENABLED || CANVAS_PRESS) {
            val cgt = transformFor(child.id)
            if (cgt != null && (cgt.opacity < 0.999f || cgt.hasNonIdentity() || !cgt.heightOverride.isNaN())) continue
        }
        if (!scene.hasOpaqueBackground(child, 255)) continue
        if (child.radiusTL > 0f || child.radiusTR > 0f || child.radiusBR > 0f || child.radiusBL > 0f) continue
        if (child.shownX <= 0.5f &&
            child.shownY <= 0.5f &&
            child.shownX + child.shownWidth >= node.shownWidth - 0.5f &&
            child.shownY + child.shownHeight >= node.shownHeight - 0.5f
        ) {
            return true
        }
    }
    return false
}

internal fun drawBoxBorders(
    canvas: Canvas,
    wPx: Float,
    hPx: Float,
    bt: Float,
    br: Float,
    bb: Float,
    bl: Float,
    cTop: Int,
    cRight: Int,
    cBottom: Int,
    cLeft: Int,
    uniformRadiusPx: Float,
    strokePaint: Paint,
    fillPaint: Paint,
) {
    if (bt <= 0f && br <= 0f && bb <= 0f && bl <= 0f) return
    val uniformWidth = bt == br && br == bb && bb == bl && bt > 0f
    val uniformColor = cTop == cRight && cRight == cBottom && cBottom == cLeft
    if (uniformWidth && uniformColor && cTop != 0) {
        strokePaint.strokeWidth = bt
        strokePaint.color = cTop
        val half = bt * 0.5f
        if (uniformRadiusPx > 0f) {
            val r = (uniformRadiusPx - half).coerceAtLeast(0f)
            canvas.drawRoundRect(half, half, wPx - half, hPx - half, r, r, strokePaint)
        } else {
            canvas.drawRect(half, half, wPx - half, hPx - half, strokePaint)
        }
        return
    }
    if (bt > 0f && cTop != 0) {
        fillPaint.color = cTop
        canvas.drawRect(0f, 0f, wPx, bt, fillPaint)
    }
    if (bb > 0f && cBottom != 0) {
        fillPaint.color = cBottom
        canvas.drawRect(0f, hPx - bb, wPx, hPx, fillPaint)
    }
    if (bl > 0f && cLeft != 0) {
        fillPaint.color = cLeft
        canvas.drawRect(0f, 0f, bl, hPx, fillPaint)
    }
    if (br > 0f && cRight != 0) {
        fillPaint.color = cRight
        canvas.drawRect(wPx - br, 0f, wPx, hPx, fillPaint)
    }
}

// Core chooses the observed axis. A clipped child can overflow in both directions.
internal fun SceneNode.changesReportOffset(x: Float, y: Float) = if (reportsScrollX) x != scrollX else y != scrollY

internal fun SceneNode.moveScroll(x: Float, y: Float): Boolean {
    val changed = changesReportOffset(x, y)
    scrollX = x
    scrollY = y
    return changed
}

internal interface VideoTouch {
    val accessibilityView: android.view.View? get() = null
    fun hitsBar(fromBottomDp: Float): Boolean
    fun tap()
}

internal fun shouldFirePressOnUp(
    dragging: Boolean,
    downTargetId: Int,
    downTargetGen: Int,
    scene: SceneState,
    downX: Float,
    downY: Float,
    upX: Float,
    upY: Float,
    touchSlopPx: Float,
    videoTap: VideoTouch? = null,
): Boolean {
    if (dragging || downTargetId == 0) return false
    // The down point passed the transformed hit test. Motion within slop stays a tap.
    if (ExactCanvasView.exceededTouchSlop(abs(upX - downX), abs(upY - downY), touchSlopPx)) return false
    val live = scene.nodes[downTargetId] ?: return false
    if (live.inert || live.isDisabled || live.isPointerNone || live.generation != downTargetGen) return false
    if (EXACT_VIDEO_CONTROLS_ENABLED && videoTap != null) {
        return live.kind == KIND_VIDEO && scene.videoControls?.invoke(live.id) === videoTap
    }
    return live.isPressable
}

internal fun OverScroller.releaseScroll(
    scene: SceneState, node: SceneNode, across: Boolean, velocity: Float, minVelocity: Int, density: Float,
    travel: CanvasFlingTravel? = null,
): Boolean {
    val maximum = if (across) node.maxScrollX else node.maxScrollY
    val coast = abs(velocity) >= minVelocity
    if (maximum <= 0f || (!coast && !SCROLL_SNAP)) return false
    val x = (node.scrollX * density).roundToInt()
    val y = (node.scrollY * density).roundToInt()
    val speed = travel?.start(across, velocity, if (across) x else y) ?: velocity.toInt()
    if (coast) {
        val limit = (maximum * density).roundToInt()
        if (across) {
            fling(x, y, speed, 0, 0, limit, y, y)
        } else {
            fling(x, y, 0, speed, x, x, 0, limit)
        }
    }
    if (!SCROLL_SNAP) return coast

    // Choose in document points before rounding the destination to a display pixel.
    val projected = when {
        !coast -> if (across) node.scrollX else node.scrollY
        across -> finalX / density
        else -> finalY / density
    }
    val target = scene.snapTarget(node, across, projected)
    if (target == projected) return coast
    val delta = (target * density).roundToInt() - (if (across) x else y)
    if (delta == 0) {
        if (coast) forceFinished(true)
        return false
    }
    startScroll(x, y, if (across) delta else 0, if (across) 0 else delta)
    return true
}

internal fun isUnboundedQuiet(quietLo: Float, quietHi: Float): Boolean =
    quietLo == Float.NEGATIVE_INFINITY && quietHi == Float.POSITIVE_INFINITY

internal fun shouldWakeForScroll(y: Float, quietLo: Float, quietHi: Float, force: Boolean): Boolean =
    !isUnboundedQuiet(quietLo, quietHi) && (force || y < quietLo || y > quietHi)

// A canvas allows one offset in flight. Keep the last delivered and deferred
// identities separate so scene writes can supersede only the affected axis.
internal class CanvasScrollReports(private val scene: SceneState, private val onScrollReport: (Int, Float) -> Unit) {
    private var deferred: ScrollOwner? = null
    private var pendingScrolls = if (LIST_REVEALS || CANVAS_REVEALS) LinkedHashMap<Int, ScrollOwner>() else null
    private var root = 0
    private var lastReported: ScrollOwner? = null
    private var lastReportedOffset = -1f
    private var scrollReportInFlight = false
    private var writesQueuedAt = -1L

    fun discardAuthored(root: Int = this.root, captured: Int = 0) {
        this.root = root
        fun lost(owner: ScrollOwner) = scene.nodes[owner.id]?.let {
            owner.matches(it) && scene.canReplayScroll(it, root, owner.throughFade || owner.id == captured)
        } != true

        // The reply still releases the queue, but cannot silence an owner that reappears.
        lastReported = lastReported?.takeUnless(::lost)
        pendingScrolls?.let { if (it.isNotEmpty()) it.values.removeAll(::lost) }
        // A reveal can replace the queued write before the final gesture sync.
        deferred = deferred?.takeUnless {
            lost(it) || (writesQueuedAt != scene.applyStamp && scene.replaceDeferredScroll(it.id, it.generation, it.across))
        }
    }

    fun resetAuthored() {
        lastReported = lastReported?.takeUnless { scene.wroteScroll(it.id, it.across) }
        pendingScrolls?.values?.removeAll { scene.replaceDeferredScroll(it.id, it.generation, it.across) }
    }

    fun queueWrites(root: Int) {
        this.root = root
        pendingScrolls = scene.queueScrollWrites(pendingScrolls, root)
        deferred = deferred?.takeUnless { pendingScrolls?.containsKey(it.id) == true }
        writesQueuedAt = scene.applyStamp
    }

    fun pendingFor(node: SceneNode): Boolean =
        deferred?.matches(node) == true || pendingScrolls?.get(node.id)?.matches(node) == true

    // A tap, a vanished target or a new bound can end the animator without a final movement.
    fun finishReveal(node: SceneNode) {
        if (pendingFor(node) && scene.canReplayScroll(node, root) &&
            (!LIST_PLACEMENT || node.reportsScrollX || !scene.placements.owns(node))
        ) offer(node, force = true)
    }

    fun discard(id: Int) {
        if (lastReported?.id == id) lastReported = null
        if (deferred?.id == id) deferred = null
        pendingScrolls?.remove(id)
    }

    fun sendPending(captured: Int = 0, moving: Int = 0) {
        val pending = pendingScrolls ?: return
        if (scrollReportInFlight) return
        // Only the reply tells us whether the displaced drag still needs to wake the engine.
        val held = pending[if (captured != 0) captured else moving]
        val node = held?.let { scene.nodes[it.id] }
        if (held != null && !held.settled && node != null && held.matches(node) &&
            node.reportOffset in node.quietLo..node.quietHi
        ) {
            deferred?.let { pending[it.id] = it }
            deferred = pending.remove(held.id)
        }
        scene.takePendingScroll(pending, root, captured)?.let { offer(it, force = true) }
    }

    fun complete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float) {
        scrollReportInFlight = false
        val owner = lastReported ?: return
        if (hasDelta || nodeId != owner.id) return
        val node = scene.nodes[nodeId] ?: return
        if (owner.matches(node) && quietLo <= quietHi) {
            node.quietLo = quietLo
            node.quietHi = quietHi
        }
    }

    fun offer(node: SceneNode, force: Boolean) {
        if (LIST_PLACEMENT && !node.reportsScrollX && scene.placements.move(scene, node, force)) {
            discard(node.id)
            return
        }
        val offset = node.reportOffset
        if (isUnboundedQuiet(node.quietLo, node.quietHi)) {
            discard(node.id)
            return
        }
        val defer = scrollReportInFlight || !shouldWakeForScroll(offset, node.quietLo, node.quietHi, force)
        val owner = if (defer && force) ScrollOwner(node, settled = true) else ownerOf(node)
        if (defer && pendingScrolls == null && deferred?.let { it.id != node.id } == true) {
            pendingScrolls = LinkedHashMap()
        }
        val pending = pendingScrolls
        // An element reveal has its own animator and can overlap a fling or another reveal.
        if (defer && CANVAS_REVEALS && scene.revealing(node.id)) {
            if (deferred?.id == node.id) deferred = null
            checkNotNull(pending)[node.id] = owner
        } else if (pending != null) {
            deferred = pending.nextDeferred(deferred, owner, defer)
        } else if (defer || deferred?.id == node.id) {
            deferred = if (defer) owner else null
        }
        if (defer) return
        if (!force && lastReported === owner && offset == lastReportedOffset) return
        lastReported = owner
        lastReportedOffset = offset
        // A captured move can report a hidden write before visibility returns.
        scene.scrollRequests?.get(node.id)?.takeIf {
            it.generation == owner.generation && it.across == owner.across
        }?.reportDue = false
        scrollReportInFlight = true
        onScrollReport(node.id, lastReportedOffset)
    }

    private fun ownerOf(node: SceneNode): ScrollOwner =
        lastReported?.takeIf { it.matches(node) }
            ?: deferred?.takeIf { !it.settled && it.matches(node) }
            ?: ScrollOwner(node)

    fun flush(settled: Boolean = true, captured: Int = 0) {
        if (scrollReportInFlight) {
            if (!settled) return
            // A sibling reveal can move the last drag sample into the pending queue.
            val last = deferred?.takeIf { captured == 0 || it.id == captured } ?: pendingScrolls?.get(captured) ?: return
            val node = scene.nodes[last.id] ?: return
            if (!last.matches(node)) return
            val faded = captured != 0 && !scene.canReplayScroll(node, root) &&
                scene.canReplayScroll(node, root, captured = true)
            if (faded || !last.settled) {
                val report = ScrollOwner(node, throughFade = faded, settled = true)
                if (last === deferred) deferred = report else pendingScrolls?.put(captured, report)
            }
            return
        }
        val owner = deferred ?: return
        val node = scene.nodes[owner.id]
        val held = owner.id == captured
        deferred = null
        if (node != null && owner.matches(node) &&
            scene.canReplayScroll(node, root, held || owner.throughFade)
        ) offer(node, force = settled || owner.settled)
    }
}
