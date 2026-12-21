package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import exact.android.images.ImageStore
import android.os.Build
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.EdgeEffect
import exact.android.GestureController.TouchDecision
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val PAGE_ARTWORK = ExactPredictiveBack.ENABLED && EXACT_NATIVE_VIEWS_ENABLED

/**
 * HWUI RenderNode-backed scene canvas with native OverScroller physics, API 35+ adaptive
 * refresh rate velocity hints, quiet-interval scroll filtering, hardware BitmapShader
 * rounded imagery, and native AccessibilityNodeProvider.
 */
class ExactCanvasView(
    context: Context,
    internal val scene: SceneState,
    private val measurer: TextMeasurer,
    @field:JvmSynthetic @JvmField internal val images: ImageStore,
    private val vectors: ExactVectorRenderer,
    private val themeState: ExactThemeState,
    private val onPress: (Long, Int, Int) -> Unit,
    onScrollReport: (Int, Float) -> Unit,
    private val onGestureCommit: (Long, Int, Int, Int, String) -> Unit,
    // A scroll the view applies itself, before the session hears of it: native fields move.
    private val onLocalScroll: () -> Unit,
) : StackSurface(context) {
    private val density = resources.displayMetrics.density
    private val symbols = ExactSymbolRenderer()
    internal fun releaseSettlement(id: Int, wireKind: Int) = gestures.releaseSettlement(id, wireKind)
    internal fun gestureTransform(id: Int): GestureController.TransformState? = gestures.transformFor(id)
    internal fun hasActiveGestureTransforms(): Boolean = gestures.hasActiveTransforms()
    internal fun hiddenReorderRowId(): Int = gestures.hiddenReorderRowId
    private var nativeTransformListener: (() -> Unit)? = null
    private var videoTransformListener: (() -> Unit)? = null
    internal var fieldTransformListener: (() -> Unit)? = null
    internal fun setNativeViewTransformListener(listener: (() -> Unit)?) {
        nativeTransformListener = listener
    }
    internal fun setVideoTransformListener(listener: (() -> Unit)?) {
        videoTransformListener = listener
    }
    private var hardwareLayerRefs: Int = 0
    internal fun acquireHardwareLayer() {
        if (hardwareLayerRefs++ == 0) setLayerType(LAYER_TYPE_HARDWARE, null)
    }
    internal fun releaseHardwareLayer() {
        if (hardwareLayerRefs > 0 && --hardwareLayerRefs == 0) setLayerType(LAYER_TYPE_NONE, null)
    }
    internal var videoVisibleCheck: ((Int) -> Boolean)? = null
    internal var videoLiveSpecCheck: ((Int) -> Boolean)? = null
    internal var videoSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewPreLayerPunch: NativeViewPreLayerPunch? = null
    // A supplied rectangle enters in screen pixels and returns in the leaf's local coordinates.
    internal var nativeViewPunchClipOut: ((Canvas, Int, Float, Float, Float, RectF?) -> Int)? = null
    internal var hasVisibleNativeViewAt: ((Float, Float) -> Boolean)? = null
    internal inline val nativeViewsEnabled: Boolean
        get() = EXACT_NATIVE_VIEWS_ENABLED && (nativeViewAncestorCheck != null || scene.trackNativeViews)
    // Scene retirement can recycle the velocity tracker before the last finger lifts.
    private var touchOwner = -1

    internal fun dispatchNativeViewHandoffTouch(origin: Int, event: MotionEvent): Boolean =
        handleTouch(event, null, origin)

    internal fun handleTouch(event: MotionEvent, fieldHit: CanvasHitResult?, origin: Int = 0): Boolean =
        routeCanvasTouch(touchOwner, origin, event.actionMasked, { touchOwner = it }) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN && touchOwner == origin) {
                event.dispatchCancel { processTouch(it, null) }
            }
            // A moving pane can put an unrelated control at the original screen position.
            val hit = if (EXACT_NATIVE_VIEWS_ENABLED && origin != 0 && event.actionMasked == MotionEvent.ACTION_DOWN) {
                hitTest(event.x / density, event.y / density).also {
                    if (it.nativeViewId != origin) return@routeCanvasTouch false
                }
            } else fieldHit
            processTouch(event, hit)
        }

    internal val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val minFlingVel = ViewConfiguration.get(context).scaledMinimumFlingVelocity
    private val maxFlingVel = ViewConfiguration.get(context).scaledMaximumFlingVelocity
    private val gestures: GestureController = GestureController(
        this,
        scene,
        density,
        touchSlop / density,
        onCommit = { nodeId, wireKind, payload ->
            val node = scene.nodes[nodeId]
            if (node == null) {
                if (wireKind == 17) rejectReorderHold()
                return@GestureController
            }
            onGestureCommit(scene.revision, nodeId, node.generation, wireKind, payload)
        },
        onAutoScroll = { node, force ->
            scrolledLocally(node)
            if (!node.reportsScrollX) reports.offer(node, force = force)
        },
        onTransformsChanged = { ax.onVisibilityGeometryChanged() },
    )
    internal val ax: CanvasAccessibility = CanvasAccessibility(
        this,
        scene,
        gestures,
        onPress,
        onScrollAction = { node, step ->
            if (CANVAS_REVEALS) scene.cancelReveals(this)
            applyScroll(node, step, true)
        },
    )

    private val primitives = CanvasPrimitives(density, measurer, vectors, themeState)

    private val edges = Array(4) { EdgeEffect(context) }
    private var edgeOwner: Any? = null
    private var velocityTracker: VelocityTracker? = null

    internal var surfaceActive = true
        private set
    private var activeScrollId: Int = 0
        set(value) {
            if (field != value && edgeOwner != null) {
                edges.forEach { it.finish() }
                edgeOwner = null
                invalidate()
            }
            field = value
        }
    private var activeScrollAxis: Int = SCROLL_AXIS_NONE
    private var downHit: CanvasHitResult? = null
    private var downTargetId: Int = 0
    private var downTargetGen: Int = 0
    private var downTargetRev: Long = 0L
    private var downX: Float = 0f
    private var downY: Float = 0f
    private var lastX: Float = 0f
    private var lastY: Float = 0f
    private var dragging: Boolean = false
    private val reports = CanvasScrollReports(scene, onScrollReport)
    private val fling = CanvasFling(this, density, reports)
    private var lastGesturesVersion: Int = -1


    init {
        if (CANVAS_KEYFRAMES) installExitPainter { rec, node, w, h ->
            if (ExactPredictiveBack.ENABLED && predictiveBack?.isActive == true) false else {
                drawNodeBody(rec, node, w, h, childrenCanCache = false, suppressVideoPunch = true, opacity = 1f)
                true
            }
        }
        if (CANVAS_REFRESH) bindRefresh(scene, onGestureCommit)
        gestures.onTransformUpdated = {
            nativeTransformListener?.invoke()
            videoTransformListener?.invoke()
            fieldTransformListener?.invoke()
        }
        isFocusable = true
        isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    internal fun exposedAccessibilityIds(): Set<Int> = ax.exposedVirtualIds()

    internal fun layoutFrame() {
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        gestures.onTransformUpdated?.invoke()
        invalidate()
        ax.onVisibilityGeometryChanged()
    }

    internal fun syncGesturesFromScene() {
        // A sheet can detach and settle a drag before onSceneUpdated runs. Authored writes win.
        reports.discardAuthored(renderRootOverride, capturedScroll)
        if (LAYOUT_PANS) gestures.refreshLayoutPans(downHit)
        if (lastGesturesVersion != scene.gesturesVersion) {
            lastGesturesVersion = scene.gesturesVersion
            val hadHandoff = gestures.handoffPointerId >= 0
            gestures.syncFromScene()
            if (hadHandoff && gestures.handoffPointerId < 0) finishHandoff { cancelScroll() }
        }
    }

    fun onSceneUpdated() {
        if (CANVAS_SELECTION) validateSelection()
        if (CANVAS_REFRESH) validateRefresh()
        syncGesturesFromScene()
        fling.reconcile()
        val lostHit = activeScrollAxis == SCROLL_AXIS_NONE && downHit?.refreshScrollers(scene) == false
        val lostOwner = activeScrollId != 0 &&
            (scene.isHiddenByCoverOrInert(activeScrollId, renderRootOverride) ||
                downHit?.live(scene, activeScrollId, renderRootOverride, captured = draggingScroll) == false ||
                (edgeOwner != null && scene.nodes[activeScrollId]?.inputToken !== edgeOwner))
        if (lostHit || lostOwner) {
            if (lostOwner && downHit?.owns(scene.nodes[activeScrollId]) == true) reports.discard(activeScrollId)
            finishPlacementDrag()
            if (dragging) {
                releaseEdges()
                reportVelocity(0f)
            }
            if (gestures.retireScrollHandoff(activeScrollId) || lostHit) finishHandoff {}
            activeScrollId = 0
            activeScrollAxis = SCROLL_AXIS_NONE
        }
        ripple.reconcile()
        invalidate()
        ax.onSceneUpdated()
        reports.sendPending(capturedScroll, movingScroll)
    }

    internal fun scrolledLocally(node: SceneNode, syncOverlays: Boolean = true) {
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        cancelActivePress()
        if (syncOverlays) onLocalScroll()
        ax.scrolled(node)
    }

    internal fun cancelActivePress() {
        downTargetId = 0
        downTargetGen = 0
        ripple.cancel()
    }

    internal fun cancelActiveInteractionForPredictiveBack() = cancelInteraction()

    internal fun applyAuthoredScroll() {
        reports.discardAuthored(renderRootOverride, capturedScroll)
        reports.resetAuthored()
        fling.interruptWrites()
        reports.queueWrites(renderRootOverride)
    }

    private val revealBusy get() = dragging || gestures.isReorderAutoScrolling()
    private val revealDrag get() = if (revealBusy) activeScrollId else 0
    internal val canAnimateReveal get() = touchOwner == -1 && !revealBusy
    internal fun finishReveal(node: SceneNode) = reports.finishReveal(node)

    internal fun admitReveal(node: SceneNode, moving: Boolean): Boolean {
        fling.interruptReveal(node.id, moving)
        if (!moving || node.id != revealDrag) return true
        reports.offer(node, force = true)
        return false
    }

    internal fun revealRows(buf: java.nio.ByteBuffer, finalBatch: Boolean = true) {
        if (LIST_REVEALS) fling.revealRows(buf, !finalBatch || !canAnimateReveal, revealDrag)
    }

    internal fun cancelInteraction() {
        if (CANVAS_REVEALS) scene.cancelReveals(this)
        if (CANVAS_SELECTION) clearSelection()
        if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
        cancelActivePress()
        if (dragging) reportVelocity(0f)
        if (fling.running) {
            fling.stop()
            reports.flush()
        }
        finishTouch()
        releaseEdges()
    }

    private fun finishPlacementDrag() {
        if (LIST_PLACEMENT && activeScrollAxis == SCROLL_AXIS_Y && !fling.owns(activeScrollId)) {
            scene.placements.rest(scene, activeScrollId, downHit)
        }
    }

    private fun finishTouch() {
        finishPlacementDrag()
        if (CANVAS_REFRESH) cancelRefresh()
        dragging = false
        activeScrollAxis = SCROLL_AXIS_NONE
        downHit = null
        downTargetId = 0
        downTargetGen = 0
        releaseVelocityTracker()
    }

    private fun releaseEdges() = edges.forEach { it.onRelease() }

    private fun pullEdge(node: SceneNode, horizontal: Boolean, delta: Float) {
        if (edgeOwner !== node.inputToken) edges.forEach { it.finish() }
        edgeOwner = node.inputIdentity()
        // Clockwise from the top. Keep the gesture distance in window units.
        val side = if (horizontal) {
            if (delta > 0) 3 else 1
        } else {
            if (delta > 0) 0 else 2
        }
        edges[side].onPull(abs(delta) / (if (horizontal) width else height).coerceAtLeast(1))
        invalidate()
    }

    private fun ensurePredictiveBack(): PredictiveBackController =
        predictiveBack ?: PredictiveBackController().also { predictiveBack = it }

    private fun ensurePbRender(): ExactPredictiveBackRenderer =
        pbRender ?: ExactPredictiveBackRenderer(density) {
            val pb = predictiveBack
            if (!isAttachedToWindow || pb == null) {
                cancelPredictiveBackImmediate(clearGestureFence = true)
                return@ExactPredictiveBackRenderer
            }
            val more = pb.stepAnimation(SystemClock.uptimeMillis())
            if (!more) pbRender?.discardExitSnapshot()
            notifyPredictiveBackTransform()
            invalidate()
            if (more) pbRender?.stepRunnable?.let { postOnAnimation(it) }
        }.also { pbRender = it }

    private fun currentPredictiveBackFrame(): ExactPredictiveBack.StackFrame? {
        if (!ExactPredictiveBack.ENABLED) return null
        val pb = predictiveBack ?: return null
        if (!pb.isActive) return null
        val outNode = if (pb.outgoingNodeId != 0) scene.nodes[pb.outgoingNodeId] else null
        val wPx = if (outNode != null && outNode.width > 0f) outNode.width * density else width.toFloat()
        val hPx = if (outNode != null && outNode.height > 0f) outNode.height * density else height.toFloat()
        return pb.currentFrame(wPx, hPx, density)
    }

    private fun notifyPredictiveBackTransform() {
        if (!ExactPredictiveBack.ENABLED) return
        val listener = onPredictiveBackTransformChanged ?: return
        val pb = predictiveBack
        val outId = if (renderRootOverride == 0 && pb != null && pb.isActive) pb.outgoingNodeId else 0
        val frame = if (outId != 0) currentPredictiveBackFrame() else null
        if (frame != null) {
            val origin = ExactPredictiveBack.absOriginPx(scene, outId, density)
            listener(frame, outId, ExactPredictiveBack.unpackOriginX(origin), ExactPredictiveBack.unpackOriginY(origin))
        } else {
            listener(null, 0, 0f, 0f)
        }
    }

    private var commitSafetyRunnable: Runnable? = null
    private var commitSafetyToken: Long = 0L

    private fun clearCommitSafetyTimer() {
        commitSafetyRunnable?.let { removeCallbacks(it) }
        commitSafetyToken = 0L
    }

    private fun scheduleCommitSafetyTimer(token: Long) {
        commitSafetyRunnable?.let { removeCallbacks(it) }
        commitSafetyToken = token
        val r = commitSafetyRunnable ?: Runnable {
            val pb = predictiveBack
            if (pb != null && pb.onCommitTimeout(commitSafetyToken)) {
                commitSafetyToken = 0L
                pbRender?.discardExitSnapshot()
                swallowingTouchForPredictiveBack = false
                notifyPredictiveBackTransform()
                invalidate()
            }
        }.also { commitSafetyRunnable = it }
        postDelayed(r, ExactPredictiveBack.COMMIT_SAFETY_TIMEOUT_MS)
    }

    fun onPredictiveBackStarted(swipeEdge: Int, touchYPx: Float, hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = ensurePredictiveBack()
        val wasActive = pb.isActive
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            pbRender?.discardExitSnapshot()
        }
        val crossing = cancelPageMotion()
        val started = pb.onStarted(scene, swipeEdge, touchYPx, ExactPredictiveBack.isReducedMotion(), hasOpenDialog, crossing)
        if (started) {
            if (outgoingHasRenderConflict(pb)) {
                cancelInteraction()
                pb.suppressVisualPreviewKeepSwipe(atStart = true)
            } else {
                ensurePbRender()
                cancelActiveInteractionForPredictiveBack()
            }
        }
        if (wasActive || pb.isActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackProgressed(progress: Float, swipeEdge: Int, touchYPx: Float) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        if (pb.onProgressed(progress, swipeEdge, touchYPx)) {
            if (outgoingHasRenderConflict(pb)) {
                pb.suppressVisualPreviewKeepSwipe()
                pbRender?.discardExitSnapshot()
            }
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackCancelled() {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        if (pb.onCancelled(SystemClock.uptimeMillis())) {
            postOnAnimation(ensurePbRender().stepRunnable)
        } else if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            pbRender?.discardExitSnapshot()
        }
        if (wasActive || pb.isActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackInvoked(): Long {
        if (!ExactPredictiveBack.ENABLED) return -1L
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        val pb = ensurePredictiveBack()
        val token = pb.onInvoked()
        if (pb.phase == ExactPredictiveBack.Phase.COMMITTING) {
            if (token > 0L) scheduleCommitSafetyTimer(token)
            if (!pb.isActive) pbRender?.discardExitSnapshot()
        } else if (!pb.isActive) {
            clearCommitSafetyTimer()
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
        return token
    }

    fun lastPredictiveBackExpectedVisit(): Long =
        if (ExactPredictiveBack.ENABLED) {
            predictiveBack?.lastInvokedExpectedVisit ?: ExactPredictiveBack.UNSET_VISIT
        } else {
            ExactPredictiveBack.UNSET_VISIT
        }

    private fun previewConflictCheck(): ((Int) -> Boolean)? {
        val vidCheck = if (EXACT_NATIVE_VIEWS_ENABLED) (videoSpecAncestorCheck ?: videoAncestorCheck) else videoAncestorCheck
        if (!EXACT_NATIVE_VIEWS_ENABLED || (nativeViewSpecAncestorCheck == null && nativeViewAncestorCheck == null)) {
            return vidCheck
        }
        val nvCheck = nativeViewSpecAncestorCheck ?: nativeViewAncestorCheck
        return { id ->
            vidCheck?.invoke(id) == true || nvCheck?.invoke(id) == true
        }
    }
    fun onPredictiveBackSceneUpdated(hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val transitioned = pb.onSceneUpdated(scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            clearCommitSafetyTimer()
        }
        if (pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
            val r = ensurePbRender().stepRunnable
            removeCallbacks(r)
            postOnAnimation(r)
        } else if (transitioned) {
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
        } else if (pb.isActive && outgoingHasRenderConflict(pb)) {
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
            pb.suppressVisualPreviewKeepSwipe()
        }
        notifyPredictiveBackTransform()
    }

    fun onPredictiveBackCommitSettled(token: Long, hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val needsAnim = pb.onCommitSettled(token, scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            clearCommitSafetyTimer()
        }
        if (needsAnim) {
            val r = ensurePbRender().stepRunnable
            removeCallbacks(r)
            postOnAnimation(r)
        } else if (!pb.isActive) {
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
    }

    fun onPredictiveBackCallbackUnregistered() {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive
        pb.onCallbackUnregistered()
        if (!pb.isActive) {
            clearCommitSafetyTimer()
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
            swallowingTouchForPredictiveBack = false
            if (wasActive) {
                notifyPredictiveBackTransform()
                invalidate()
            }
        }
    }

    fun cancelPredictiveBackImmediate(clearGestureFence: Boolean = false) {
        if (!ExactPredictiveBack.ENABLED) return
        clearCommitSafetyTimer()
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        swallowingTouchForPredictiveBack = false
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive
        pb.resetImmediate(clearGestureFence)
        if (wasActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    internal fun revealField(focus: FieldFocus): Boolean {
        val moved = focus.reveal(scene, renderRootOverride) { node, y ->
            if (CANVAS_REVEALS) scene.retireRevealAxes(node.id, x = false, y = true)
            applyScroll(node, ScrollStepResult(node.scrollX, y), force = true, syncOverlays = false)
        }
        // An outer scroller can still clip the field until every offset has been applied.
        if (moved) onLocalScroll()
        return moved
    }

    internal fun applyScroll(node: SceneNode, step: ScrollStepResult, force: Boolean, syncOverlays: Boolean = true) {
        if (fling.running && (!LIST_PLACEMENT || fling.owns(node.id))) {
            fling.stop(report = !fling.owns(node.id) || !node.changesReportOffset(step.nextX, step.nextY))
        }
        val report = node.moveScroll(step.nextX, step.nextY)
        scrolledLocally(node, syncOverlays)
        if (report) reports.offer(node, force)
        invalidate()
    }

    fun destroyGestures() {
        cancelInteraction()
        if (CANVAS_KEYFRAMES) scene.keyframes.detach(this)
        gestures.destroy()
    }

    fun rejectReorderHold() = gestures.rejectReorderHold()

    fun onScrollReportComplete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float) {
        reports.complete(nodeId, hasDelta, quietLo, quietHi)
        reports.sendPending(capturedScroll, movingScroll)
        reports.flush(!revealBusy && !fling.running, capturedScroll)
    }

    internal fun reportVelocity(pxPerSec: Float) {
        if (Build.VERSION.SDK_INT >= 35) {
            try {
                frameContentVelocity = abs(pxPerSec)
            } catch (_: Throwable) {
            }
        }
    }

    internal val ripple = PressRipple(this, scene, density)

    internal var predictiveBack: PredictiveBackController? = null
        private set
    private var pbRender: ExactPredictiveBackRenderer? = null
    internal var onPredictiveBackTransformChanged: ((ExactPredictiveBack.StackFrame?, Int, Float, Float) -> Unit)? = null
    private var drawPbFrame: ExactPredictiveBack.StackFrame? = null
    private var swallowingTouchForPredictiveBack: Boolean = false

    var isDarkMode: Boolean = false
    var passThroughUnclaimedTouches: Boolean = false
    var renderRootOverride: Int = 0
    var isAnnouncementSurfaceActive: () -> Boolean = { true }
    var videoAncestorCheck: ((Int) -> Boolean)? = null
    var videoPreLayerPunch: ((Canvas, SceneNode, Float, Float, Float, Float, Int, (Int) -> GestureController.TransformState?, (Canvas, SceneNode, Float, Float) -> Unit) -> Unit)? = null
    private var clearVideoPaint: Paint? = null
    private fun videoClearPaint(): Paint = clearVideoPaint ?: Paint(Paint.ANTI_ALIAS_FLAG).apply {
        xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.CLEAR)
    }.also { clearVideoPaint = it }

    override fun onDraw(canvas: Canvas) {
        if (CANVAS_KEYFRAMES) scene.keyframes.present(this, System.nanoTime())
        ripple.beginFrame()
        if (gestures.isAnimating()) ax.markGeometryStale()
        val onlyRoot = renderRootOverride
        drawPbFrame = if (ExactPredictiveBack.ENABLED && onlyRoot == 0) {
            val pb = predictiveBack
            if (pb != null && pb.isActive) {
                if (pb.outgoingNodeId != 0 && outgoingHasRenderConflict(pb)) {
                    pb.suppressVisualPreviewKeepSwipe()
                    pbRender?.discardExitSnapshot()
                    post { notifyPredictiveBackTransform() }
                    null
                } else {
                    currentPredictiveBackFrame()
                }
            } else {
                null
            }
        } else {
            null
        }
        try {
            if (onlyRoot != 0) {
                val root = scene.nodes[onlyRoot]
                if (root != null) {
                    val save = canvas.save()
                    val colX = scene.columnOf(onlyRoot)?.colX ?: 0f
                    canvas.translate(-(root.shownX + colX + scene.transforms.dx(root)) * density, -(root.shownY + scene.transforms.dy(root)) * density)
                    drawNode(canvas, root, canCache = false, cacheDepth = 0, allowDialogRoot = true)
                    canvas.restoreToCount(save)
                }
            } else {
                for (rootId in scene.roots) {
                    if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, canvas, 0, rootId)
                    val root = scene.nodes[rootId] ?: continue
                    drawNode(canvas, root, canCache = true, cacheDepth = 0)
                }
                if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, canvas, 0, 0)
                if (ExactPredictiveBack.ENABLED) {
                    val pb = predictiveBack
                    if (pb != null && pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
                        pbRender?.drawCommitExitOverlay(canvas, density, pb)
                    }
                }
            }
            gestures.drawReorderOverlay(canvas) { rec, row ->
                drawNodeBody(
                    rec,
                    row,
                    row.width * density,
                    row.height * density,
                    childrenCanCache = false,
                    childCacheDepth = 1,
                )
            }
            ripple.endFrame()
        } finally {
            drawPbFrame = null
        }
    }

    /** The scheme's colour for text that names none. */
    private fun ink(dark: Boolean = isDarkMode): Int = themeState.onSurfaceArgb(dark)

    private fun isOccludedByOpaqueChild(node: SceneNode, parentHasRadius: Boolean): Boolean {
        val pbOutId = if (ExactPredictiveBack.ENABLED) {
            if (drawPbFrame == null) pageRoot() else predictiveBack?.outgoingNodeId ?: 0
        } else 0
        return isNodeOccludedByOpaqueChild(
            scene, node, parentHasRadius, pbOutId, nativeViewsEnabled,
        ) { id -> gestures.transformFor(id) }
    }

    // In video-only products the ancestor set includes offscreen videos.
    private fun hasMountedVideo(node: SceneNode): Boolean = node.children.any { id ->
        scene.videoHost?.isVideoVisible(id) == true || videoAncestorCheck?.invoke(id) == true &&
            scene.nodes[id]?.let(::hasMountedVideo) == true
    }

    private fun isRotatedOverlayChild(child: SceneNode, cgt: GestureController.TransformState?): Boolean =
        EXACT_NATIVE_VIEWS_ENABLED &&
            cgt != null &&
            (cgt.rotateDeg != 0f || cgt.scale != 1f) &&
            (child.kind == KIND_VIDEO ||
                videoAncestorCheck?.invoke(child.id) == true ||
                (nativeViewsEnabled && child.kind == KIND_NATIVE_VIEW))

    private fun drawNode(
        canvas: Canvas,
        node: SceneNode,
        canCache: Boolean,
        cacheDepth: Int = 0,
        clipLeftDp: Float = Float.NEGATIVE_INFINITY,
        clipRightDp: Float = Float.POSITIVE_INFINITY,
        clipTopDp: Float = Float.NEGATIVE_INFINITY,
        clipBottomDp: Float = Float.POSITIVE_INFINITY,
        allowDialogRoot: Boolean = false,
        suppressVideoPunch: Boolean = false,
        parentXPx: Float = 0f,
        parentYPx: Float = 0f,
        alignNative: Boolean = true,
    ) {
        val pbFrame = if (ExactPredictiveBack.ENABLED) drawPbFrame else null
        val pb = if (ExactPredictiveBack.ENABLED && pbFrame != null) predictiveBack else null
        val isIncomingPreview = ExactPredictiveBack.ENABLED && pb != null && pb.isIncomingNode(node.id)
        val allowCovered = ExactPredictiveBack.ENABLED && isIncomingPreview && pb.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT
        val isOutgoingPreview = ExactPredictiveBack.ENABLED && pb != null && node.id == pb.outgoingNodeId
        if ((!allowCovered && node.coveredForPaint) || (node.isDialogRoot && !allowDialogRoot) ||
            node.opacity <= 0f || node.id == gestures.hiddenReorderRowId ||
            (primitives.isInvisibleLeaf(node, scene) && !(CANVAS_KEYFRAMES && scene.keyframes.hasExits(node.id)))) return
        if (CANVAS_KEYFRAMES && (!ExactPredictiveBack.ENABLED || !recordingPage)) scene.keyframes.painted(node, this)
        val gt = gestures.transformFor(node.id)
        val colEntry = scene.columnOf(node.id)
        val colOffsetXPx = (colEntry?.colX ?: 0f) * density
        val xPx = (node.shownX + scene.transforms.dx(node)) * density + colOffsetXPx
        val yPx = (node.shownY + scene.transforms.dy(node)) * density
        if (ExactPredictiveBack.ENABLED && drawDeparture(canvas, node.id, xPx, yPx)) return
        val wPx = node.shownWidth * density
        val effHeightDp = gt.heightOr(node.shownHeight)
        val hPx = effHeightDp * density
        if (wPx <= 0f && hPx <= 0f && node.children.isEmpty()) return
        val colClipWPx = if (colEntry != null) colEntry.colW * density else 0f
        val hasVideoDescendant = videoAncestorCheck?.invoke(node.id) == true
        val hasNativeViewDescendant = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true
        val hasOverlayDescendant = hasVideoDescendant || hasNativeViewDescendant
        val isOverlayLeaf = node.kind == KIND_VIDEO || (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW)
        if (nativeViewsEnabled && gt != null && (gt.opacity <= 0f || gt.scale <= 0f) && (isOverlayLeaf || hasNativeViewDescendant)) return

        val shouldCache = canCache &&
            (!ExactPredictiveBack.ENABLED || !bypassPageCache(node.id)) &&
            canvas.isHardwareAccelerated &&
            !node.isScrollable && !node.animatingLayout &&
            !scene.scrollAncestors.contains(node.id) &&
            !scene.gestureAncestors.contains(node.id) &&
            !scene.isOverflowAncestor(node.id) &&
            (!CANVAS_SHADOWS || node.shadowOverflow(scene) == 0f) &&
            (pb == null || !pb.isBypassCacheNode(node.id)) &&
            !isOverlayLeaf &&
            node.kind != KIND_SVG &&
            !hasOverlayDescendant &&
            node.children.isNotEmpty() &&
            wPx >= 1f &&
            hPx >= 1f &&
            wPx <= MAX_RENDER_NODE_PX &&
            hPx <= MAX_RENDER_NODE_PX &&
            !ripple.bypassCache(node.id)

        if (shouldCache) {
            val rn = node.recordLayer(parentXPx + xPx, parentYPx + yPx, wPx, hPx) { rec, px, py ->
                // Allow one nested RenderNode tier inside tall multi-child containers (e.g. stress branches)
                // so a single leaf mutation re-records only its enclosing group instead of all 64+ leaves.
                val nestChildren = cacheDepth == 0 && node.children.size >= 4 && hPx >= 180f * density
                drawNodeBody(
                    rec,
                    node,
                    wPx,
                    hPx,
                    childrenCanCache = nestChildren,
                    childCacheDepth = cacheDepth + 1,
                    originXPx = px,
                    originYPx = py,
                )
            }
            val save = canvas.save()
            if (gt != null && gt.hasNonIdentity()) {
                canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
                if (gt.rotateDeg != 0f) canvas.rotate(gt.rotateDeg, wPx * 0.5f, hPx * 0.5f)
                if (gt.scale != 1f) canvas.scale(gt.scale, gt.scale, wPx * 0.5f, hPx * 0.5f)
                if (gt.opacity < 0.999f) {
                    savePaintAlpha(canvas, node, wPx, hPx, gt.opacity)
                }
            } else {
                canvas.translate(xPx, yPx)
            }
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            canvas.drawRenderNode(rn)
            canvas.restoreToCount(save)
            return
        }

        if (ExactPredictiveBack.ENABLED && isIncomingPreview && pbFrame != null) {
            ensurePbRender().drawIncomingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                colClipWPx, height.toFloat(), density, gt, pbFrame,
            ) { targetCanvas ->
                drawNodeBody(
                    targetCanvas, node, wPx, hPx,
                    childrenCanCache = canCache, childCacheDepth = cacheDepth,
                    clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                    clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                    hasVideoDescendant = false, suppressVideoPunch = true,
                )
            }
            return
        }

        if (ExactPredictiveBack.ENABLED && isOutgoingPreview && pbFrame != null) {
            ensurePbRender().drawOutgoingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                colClipWPx, height.toFloat(), pbFrame, hasVideoDescendant,
            ) { targetCanvas ->
                drawNodeBody(
                    targetCanvas, node, wPx, hPx,
                    childrenCanCache = canCache, childCacheDepth = cacheDepth,
                    clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                    clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                    hasVideoDescendant = hasVideoDescendant, suppressVideoPunch = suppressVideoPunch,
                )
            }
            return
        }

        val save = canvas.save()
        if (gt != null && gt.hasNonIdentity()) {
            canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
            if (gt.rotateDeg != 0f) canvas.rotate(gt.rotateDeg, wPx * 0.5f, hPx * 0.5f)
            if (gt.scale != 1f) canvas.scale(gt.scale, gt.scale, wPx * 0.5f, hPx * 0.5f)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            if (gt.opacity < 0.999f && !isOverlayLeaf) {
                if (!suppressVideoPunch) {
                    if (hasVideoDescendant) invokePreLayerPunch(videoPreLayerPunch, canvas, node, wPx, hPx)
                    if (hasNativeViewDescendant) invokePreLayerPunch(nativeViewPreLayerPunch, canvas, node, wPx, hPx)
                }
                savePaintAlpha(canvas, node, wPx, hPx, gt.opacity)
            }
        } else {
            canvas.translate(xPx, yPx)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
        }
        // Transformed and live layout subtrees stay on the continuous vector path.
        val moving = node.animatingLayout || node.animatingTranslation || gt?.hasNonIdentity() == true
        drawNodeBody(
            canvas,
            node,
            wPx,
            hPx,
            childrenCanCache = canCache,
            childCacheDepth = cacheDepth,
            clipLeftDp = clipLeftDp,
            clipRightDp = clipRightDp,
            clipTopDp = clipTopDp,
            clipBottomDp = clipBottomDp,
            hasVideoDescendant = hasVideoDescendant,
            suppressVideoPunch = suppressVideoPunch,
            originXPx = if (moving) Float.NaN else if (allowDialogRoot) 0f else parentXPx + xPx,
            originYPx = if (moving) Float.NaN else if (allowDialogRoot) 0f else parentYPx + yPx,
            alignNative = alignNative,
        )
        canvas.restoreToCount(save)
        if (ExactPredictiveBack.ENABLED) drawPopExit(canvas, node.id, xPx, yPx)
    }

    private fun savePaintAlpha(canvas: Canvas, node: SceneNode, w: Float, h: Float, opacity: Float): Int {
        val alpha = (opacity * 255f).roundToInt().coerceIn(0, 255)
        val right = if (CANVAS_BORDER_PATTERNS) node.layerWidth(w, density) else w
        val bottom = if (CANVAS_BORDER_PATTERNS) node.layerHeight(h, density) else h
        if (CANVAS_SHADOWS) {
            val pad = node.shadowOverflow(scene) * density
            if (!pad.isFinite()) return canvas.saveLayerAlpha(null, alpha)
            if (pad > 0f) return canvas.saveLayerAlpha(-pad, -pad, right + pad, bottom + pad, alpha)
        }
        return canvas.saveLayerAlpha(0f, 0f, right, bottom, alpha)
    }

    private fun punchVideoShape(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, bounds: RectF?) {
        if (EXACT_NATIVE_VIEWS_ENABLED && node.kind == KIND_NATIVE_VIEW) {
            val s = nativeViewPunchClipOut?.invoke(canvas, node.id, density, wPx, hPx, bounds) ?: PUNCH_SKIP_HIDDEN
            if (s == PUNCH_SKIP_HIDDEN) return
            if (bounds != null) {
                canvas.drawRect(bounds.left, bounds.top, bounds.right, bounds.bottom, videoClearPaint())
            } else {
                primitives.punchClearShape(canvas, videoClearPaint(), node, wPx, hPx)
            }
            if (s >= 0) canvas.restoreToCount(s)
            return
        }
        if (EXACT_NATIVE_VIEWS_ENABLED && node.kind == KIND_VIDEO && videoVisibleCheck?.invoke(node.id) == false) return
        primitives.punchClearShape(canvas, videoClearPaint(), node, wPx, hPx)
    }

    internal fun drawNodeBody(
        canvas: Canvas,
        node: SceneNode,
        wPx: Float,
        hPx: Float,
        childrenCanCache: Boolean,
        childCacheDepth: Int = 0,
        clipLeftDp: Float = Float.NEGATIVE_INFINITY,
        clipRightDp: Float = Float.POSITIVE_INFINITY,
        clipTopDp: Float = Float.NEGATIVE_INFINITY,
        clipBottomDp: Float = Float.POSITIVE_INFINITY,
        hasVideoDescendant: Boolean = videoAncestorCheck?.invoke(node.id) == true,
        suppressVideoPunch: Boolean = false,
        opacity: Float = node.opacity,
        // Unspecified for previews, exit snapshots and drag overlays.
        originXPx: Float = Float.NaN,
        originYPx: Float = Float.NaN,
        alignNative: Boolean = false,
    ) {
        // Avoid isolating KIND_VIDEO inside saveLayerAlpha; TextureView applies effective opacity
        // directly. When an ancestor opens saveLayerAlpha around a video descendant, punch the
        // video hole on the enclosing canvas first so restoring the alpha layer does not leave
        // opaque root pixels hiding the TextureView underneath.
        val isOverlayLeaf = node.kind == KIND_VIDEO || (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW)
        val hasNativeViewDescendant = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true
        if (ExactPredictiveBack.ENABLED && recordingPage && isOverlayLeaf) {
            if (PAGE_ARTWORK && node.kind == KIND_NATIVE_VIEW) pageArtwork?.invoke(canvas, node)
            return
        }
        val alphaSave = if (opacity < 0.999f && !isOverlayLeaf) {
            if (!suppressVideoPunch) {
                if (hasVideoDescendant) invokePreLayerPunch(videoPreLayerPunch, canvas, node, wPx, hPx)
                if (hasNativeViewDescendant) invokePreLayerPunch(nativeViewPreLayerPunch, canvas, node, wPx, hPx)
            }
            savePaintAlpha(canvas, node, wPx, hPx, opacity)
        } else {
            -1
        }

        val hasRadius = node.radiusTL > 0f || node.radiusTR > 0f || node.radiusBR > 0f || node.radiusBL > 0f
        val roundedBox = if (hasRadius && !hasVideoDescendant && !hasNativeViewDescendant &&
            alphaSave < 0 && hPx == node.shownHeight * density
        ) {
            alignedRoundedBox(node, primitives.roundedBox, originXPx, originYPx, wPx, hPx)
        } else null
        if (CANVAS_SHADOWS) primitives.drawBoxShadows(
            canvas, node, wPx, hPx, density, roundedBox, if (isOverlayLeaf) gestures else null, opacity, inset = false,
        )
        val shouldPunch = !suppressVideoPunch && wPx > 0f && hPx > 0f &&
            ((node.kind == KIND_VIDEO && renderRootOverride == 0) ||
                (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW))
        if (shouldPunch) {
            val bounds = if (EXACT_NATIVE_VIEWS_ENABLED && alignNative && node.kind == KIND_NATIVE_VIEW &&
                !hasRadius && originXPx.isFinite() && originYPx.isFinite()
            ) {
                primitives.roundedBox.apply { set(originXPx, originYPx, originXPx + wPx, originYPx + hPx) }
            } else null
            punchVideoShape(canvas, node, wPx, hPx, bounds)
        } else if ((node.bgColor != 0 || (EXACT_GRADIENTS_ENABLED && scene.gradients.hasGradient(node.id))) &&
            wPx > 0f && hPx > 0f && !isOccludedByOpaqueChild(node, hasRadius)
        ) {
            primitives.drawBackground(canvas, scene, node, wPx, hPx, hasRadius, roundedBox)
        }
        if (CANVAS_SHADOWS) primitives.drawBoxShadows(
            canvas, node, wPx, hPx, density, roundedBox, if (isOverlayLeaf) gestures else null, opacity, inset = true,
        )

        if (wPx > 0f) {
            when (node.kind) {
                KIND_IMAGE -> if (hPx > 0f && node.imageUrl.isNotEmpty()) {
                    primitives.drawImage(canvas, node, wPx, hPx, originXPx, originYPx, hasRadius, images, symbols, ink())
                }
                KIND_SVG -> if (hPx > 0f) vectors.draw(canvas, node.id, wPx, hPx, density, ink(false), ink(true))
                KIND_BUTTON -> if (hPx > 0f) primitives.drawButtonCaption(canvas, scene, node, wPx, hPx, symbols, ink())
                KIND_TEXT -> primitives.drawNodeText(canvas, scene, node, wPx, hPx, isDarkMode, ink(), originYPx)
            }
        }

        if (node.isScrollable) {
            val owner = if (node.id == activeScrollId && !suppressVideoPunch) edgeOwner else null
            val more = drawScrollViewport(
                canvas, node, owner, wPx, hPx, Build.VERSION.SDK_INT >= 31, edges,
                underlay = { hasNativeViewDescendant || hasVideoDescendant && (EXACT_NATIVE_VIEWS_ENABLED || hasMountedVideo(node)) },
                overlay = { if (CANVAS_REFRESH) drawRefresh(canvas, node, wPx, hPx, themeState, isDarkMode) },
            ) { target ->
                val scSave = target.save()
                target.clipRect(0f, 0f, wPx, hPx)
                val scrollX = node.scrollX
                val scrollY = node.scrollY
                // A nonzero scroll is rounded separately on the canvas.
                val alignChildren = EXACT_NATIVE_VIEWS_ENABLED && alignNative && alphaSave < 0 &&
                    scrollX == 0f && scrollY == 0f
                target.translate(-(scrollX * density).roundToInt().toFloat(), -(scrollY * density).roundToInt().toFloat())
                val visLeft = scrollX - 64f
                val visRight = scrollX + node.shownWidth + 64f
                val visTop = scrollY - 64f
                val visBottom = scrollY + hPx / density + 64f
                for (cid in node.children) {
                    if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, target, node.id, cid)
                    val child = scene.nodes[cid] ?: continue
                    if (child.coveredForPaint && !(ExactPredictiveBack.ENABLED && drawPbFrame != null && predictiveBack?.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT && predictiveBack?.isIncomingNode(child.id) == true)) continue
                    val cgt = gestures.transformFor(child.id)
                    val cdx = scene.transforms.dx(child) + (cgt?.tx ?: 0f)
                    val cdy = scene.transforms.dy(child) + (cgt?.ty ?: 0f)
                    val ch = cgt.heightOr(child.shownHeight)
                    val nvBranch = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(child.id) == true
                    if (!nvBranch && !isRotatedOverlayChild(child, cgt) && child.canCull(scene, cgt) && (child.shownX + cdx + child.shownWidth < visLeft ||
                        child.shownX + cdx > visRight || child.shownY + cdy + ch < visTop || child.shownY + cdy > visBottom)) {
                        if (!CANVAS_SHADOWS || !child.shadowIntersects(
                                scene, child.shownX + cdx, child.shownY + cdy, child.shownWidth, ch,
                                visLeft, visRight, visTop, visBottom,
                            )) continue
                    }
                    val invCull = cgt != null && (cgt.rotateDeg != 0f || cgt.scale != 1f)
                    drawNode(
                        target,
                        child,
                        canCache = true,
                        cacheDepth = 0,
                        clipLeftDp = if (invCull) Float.NEGATIVE_INFINITY else visLeft - (child.shownX + cdx),
                        clipRightDp = if (invCull) Float.POSITIVE_INFINITY else visRight - (child.shownX + cdx),
                        clipTopDp = if (invCull) Float.NEGATIVE_INFINITY else visTop - (child.shownY + cdy),
                        clipBottomDp = if (invCull) Float.POSITIVE_INFINITY else visBottom - (child.shownY + cdy),
                        suppressVideoPunch = suppressVideoPunch,
                        parentXPx = originXPx,
                        parentYPx = originYPx,
                        alignNative = alignChildren,
                    )
                }
                if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, target, node.id, 0)
                target.restoreToCount(scSave)
            }
            if (more) postInvalidateOnAnimation()
        } else if (node.kind != KIND_SVG && (node.children.isNotEmpty() || (CANVAS_KEYFRAMES && scene.keyframes.hasExits(node.id)))) {
            val clipSave = if (node.clipEnabled) {
                canvas.save().also { primitives.clipOverflow(canvas, node, hasRadius, roundedBox) }
            } else {
                -1
            }
            val cullX = clipLeftDp.isFinite() && clipRightDp.isFinite()
            val cullY = clipTopDp.isFinite() && clipBottomDp.isFinite()
            for (cid in node.children) {
                if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, canvas, node.id, cid)
                val child = scene.nodes[cid] ?: continue
                val cgt = gestures.transformFor(child.id)
                val cdx = scene.transforms.dx(child) + (cgt?.tx ?: 0f)
                val cdy = scene.transforms.dy(child) + (cgt?.ty ?: 0f)
                val ch = cgt.heightOr(child.shownHeight)
                val nvBranch = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(child.id) == true
                if (!nvBranch && !isRotatedOverlayChild(child, cgt) && child.canCull(scene, cgt) && ((cullX && (child.shownX + cdx + child.shownWidth < clipLeftDp || child.shownX + cdx > clipRightDp)) ||
                    (cullY && (child.shownY + cdy + ch < clipTopDp || child.shownY + cdy > clipBottomDp)))) {
                    if (!CANVAS_SHADOWS || !child.shadowIntersects(
                            scene, child.shownX + cdx, child.shownY + cdy, child.shownWidth, ch,
                            clipLeftDp, clipRightDp, clipTopDp, clipBottomDp,
                        )) continue
                }
                val invCull = cgt != null && (cgt.rotateDeg != 0f || cgt.scale != 1f)
                drawNode(
                    canvas,
                    child,
                    canCache = childrenCanCache,
                    cacheDepth = childCacheDepth,
                    clipLeftDp = if (cullX && !invCull) clipLeftDp - (child.shownX + cdx) else Float.NEGATIVE_INFINITY,
                    clipRightDp = if (cullX && !invCull) clipRightDp - (child.shownX + cdx) else Float.POSITIVE_INFINITY,
                    clipTopDp = if (cullY && !invCull) clipTopDp - (child.shownY + cdy) else Float.NEGATIVE_INFINITY,
                    clipBottomDp = if (cullY && !invCull) clipBottomDp - (child.shownY + cdy) else Float.POSITIVE_INFINITY,
                    suppressVideoPunch = suppressVideoPunch,
                    parentXPx = originXPx,
                    parentYPx = originYPx,
                    // A pre-layer cutout and its translucent copy share the original path.
                    alignNative = alignNative && alphaSave < 0,
                )
            }
            if (CANVAS_KEYFRAMES) scene.keyframes.drawExits(this, canvas, node.id, 0)
            if (clipSave >= 0) canvas.restoreToCount(clipSave)
        }

        if (!nativeViewsEnabled || node.kind != KIND_NATIVE_VIEW) {
            primitives.drawBorders(canvas, node, wPx, hPx, hasRadius)
        }

        // An unstyled control's Material state layer sits over its base paint.
        // An authored feedback layer shares the pressed opacity group.
        val grouped = CANVAS_PRESS && ripple.feedbackActive
        if (!grouped && alphaSave >= 0) canvas.restoreToCount(alphaSave)
        if (ripple.isActive && (!suppressVideoPunch || (ExactPredictiveBack.ENABLED && recordingPage))) {
            ripple.drawLocal(canvas, node, wPx, hPx)
        }
        if (grouped && alphaSave >= 0) canvas.restoreToCount(alphaSave)
    }

    private fun invokePreLayerPunch(
        punch: NativeViewPreLayerPunch?, canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float,
    ) {
        punch?.invoke(
            canvas,
            node,
            wPx,
            hPx,
            density,
            height.toFloat(),
            gestures.hiddenReorderRowId,
            gestures::transformFor,
            { target, leaf, w, h -> punchVideoShape(target, leaf, w, h, null) },
        )
    }

    private fun isPointOverContractOverlay(event: MotionEvent): Boolean {
        if (!nativeViewsEnabled || density <= 0f) return false
        if (event.actionMasked == MotionEvent.ACTION_HOVER_EXIT) return false
        val hits = hitTest(event.x / density, event.y / density)
        return hits.nativeViewId == 0 && hits.hitAny
    }

    override fun dispatchHoverEvent(event: MotionEvent): Boolean {
        if (EXACT_VIDEO_CONTROLS_ENABLED && ax.isTouchExplorationActive() &&
            event.actionMasked != MotionEvent.ACTION_HOVER_EXIT
        ) {
            val hit = hitTest(event.x / density, event.y / density)
            if (hit.videoTap != null || hit.nativeViewId != 0 && scene.videoControls?.invoke(hit.nativeViewId) != null) return false
        }
        if (ax.dispatchHoverEvent(event)) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.lastHoverWasNativePassthrough) return false
        if (super.dispatchHoverEvent(event)) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.isTouchExplorationActive() && event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN)) return false
        return EXACT_NATIVE_VIEWS_ENABLED && isPointOverContractOverlay(event)
    }

    internal fun handleNativeGenericMotion(event: MotionEvent): Boolean {
        val a = event.actionMasked
        if (a == MotionEvent.ACTION_HOVER_ENTER || a == MotionEvent.ACTION_HOVER_MOVE || a == MotionEvent.ACTION_HOVER_EXIT) {
            return false
        }
        return isPointOverContractOverlay(event)
    }

    private fun releaseVelocityTracker() {
        velocityTracker?.recycle()
        velocityTracker = null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = handleTouch(event, null)

    private fun processTouch(event: MotionEvent, handoffHit: CanvasHitResult?): Boolean {
        val action = event.actionMasked
        if (LAYOUT_PANS && action != MotionEvent.ACTION_MOVE) downHit?.discardPans()
        if (ExactPredictiveBack.ENABLED && ignoreDepartureTouch(event)) return true
        if (CANVAS_REFRESH && (action == MotionEvent.ACTION_DOWN || event.pointerCount != 1)) cancelRefresh()
        if (action == MotionEvent.ACTION_DOWN) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan()
            gestures.rememberTouchOrigin(event)
        }
        if (ExactPredictiveBack.ENABLED) {
            if (swallowingTouchForPredictiveBack) {
                if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                    swallowingTouchForPredictiveBack = false
                }
                return true
            }
            val pb = predictiveBack
            if (pb != null && pb.isActive && action != MotionEvent.ACTION_CANCEL) {
                if ((pb.phase == ExactPredictiveBack.Phase.SETTLING_CANCEL ||
                        pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) &&
                    action == MotionEvent.ACTION_DOWN
                ) {
                    cancelPredictiveBackImmediate()
                } else {
                    if (action == MotionEvent.ACTION_DOWN) {
                        swallowingTouchForPredictiveBack = true
                    }
                    return true
                }
            }
        }
        if (action == MotionEvent.ACTION_DOWN) {
            cancelActivePress()
            if (!surfaceActive || !isAnnouncementSurfaceActive()) return false
        }
        if (CANVAS_SELECTION && action != MotionEvent.ACTION_DOWN && selectionTouch(event)) return true
        // The controller retires its owner on lift. Keep the id for the canvas release.
        val pan = LAYOUT_PANS && gestures.hasActivePan
        val route = action != MotionEvent.ACTION_DOWN && !pan && gestures.hasGestures()
        val owner = if (route) gestures.handoffPointerId else -1
        val decision = if (route) {
            gestures.onTouchEvent(event, SceneNode.EMPTY_INTS, activeScrollId)
        } else TouchDecision.PASS_THROUGH
        if (decision == TouchDecision.IGNORE_POINTER) {
            cancelActivePress()
            return true
        }
        if (decision == TouchDecision.CANCEL_HANDOFF) {
            finishHandoff { cancelScroll() }
            return true
        }
        val index = if (owner < 0) 0 else event.findPointerIndex(owner)
        val tracker = velocityTracker ?: VelocityTracker.obtain().also { velocityTracker = it }
        val x = if (index < 0) 0f else gestures.touchX(event, index)
        val y = if (index < 0) 0f else gestures.touchY(event, index)
        // setLocation shifts every pointer relative to index zero. Never move it to the owner.
        if (index == 0) gestures.addTouchSample(tracker, event, x, y)
        if (index > 0) gestures.addTouchSample(tracker, event, gestures.touchX(event), gestures.touchY(event))
        if (decision == TouchDecision.RELEASE_HANDOFF) {
            finishHandoff { releaseScroll(owner, index) }
            return true
        }
        val claimed = decision == TouchDecision.CLAIMED ||
            (LAYOUT_PANS && pan && gestures.continueLayoutPan(event, tracker))
        if (claimed && (action != MotionEvent.ACTION_CANCEL || owner >= 0)) {
            if (CANVAS_REFRESH) cancelRefresh()
            if (LAYOUT_PANS) downHit?.discardPans()
            if (draggingScroll) cancelScroll()
            dragging = false
            cancelActivePress()
            lastX = x
            lastY = y
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) finishTouch()
            return true
        }
        when (action) {
            MotionEvent.ACTION_DOWN -> {
                if (CANVAS_REVEALS) scene.cancelReveals(this)
                finishPlacementDrag()
                fling.onDown()
                if (CANVAS_SELECTION && selectionTouch(event)) {
                    finishTouch()
                    return true
                }
                downX = event.x
                downY = event.y
                lastX = x
                lastY = y
                dragging = false
                activeScrollAxis = SCROLL_AXIS_NONE
                val hitX = event.x / density
                val hitY = event.y / density
                val hits = handoffHit ?: hitTest(hitX, hitY)
                if ((nativeViewsEnabled || EXACT_VIDEO_CONTROLS_ENABLED) && handoffHit == null && hits.nativeViewId != 0) {
                    downTargetId = 0
                    downTargetGen = 0
                    activeScrollId = 0
                    downHit = null
                    releaseVelocityTracker()
                    return false
                }
                downTargetId = hits.pressableId
                downTargetGen = hits.pressableGen
                downTargetRev = scene.revision
                activeScrollId = hits.scrollId
                downHit = hits
                if (LAYOUT_PANS && hits.hasPan) hits.rememberPanDown(event)
                if (CANVAS_REFRESH) captureRefresh(hits)
                if (CANVAS_SELECTION && hits.hasSelection) queueSelection(scene, hits, event)
                if (passThroughUnclaimedTouches && downTargetId == 0 && activeScrollId == 0 &&
                    !(LAYOUT_PANS && hits.hasPan) && hits.gestures.isEmpty() &&
                    !(CANVAS_SELECTION && hits.hasSelection) &&
                    !(nativeViewsEnabled && hits.hitAny && hasVisibleNativeViewAt?.invoke(event.x, event.y) == true)
                ) {
                    releaseVelocityTracker()
                    return false
                }
                if (gestures.hasGestures()) {
                    gestures.onTouchEvent(event, hits.gestureChain(), hits.scrollId)
                }
                val pressed = scene.nodes[downTargetId]
                if (downTargetId != 0 && pressed != null && hits.pressableW > 0f && hits.pressableH > 0f &&
                    (!EXACT_VIDEO_CONTROLS_ENABLED || hits.videoTap == null)
                ) {
                    ripple.press(pressed, hits, primitives.contentColour(scene, pressed, ink()))
                }
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> {
                cancelActivePress()
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val starting = !dragging
                val totalDx = abs(x - downX)
                val totalDy = abs(y - downY)
                if (starting && exceededTouchSlop(totalDx, totalDy, touchSlop.toFloat())) {
                    val lock = downHit?.choose(scene, totalDx, totalDy) ?: ScrollAxisLock(0, SCROLL_AXIS_NONE)
                    if (CANVAS_REFRESH && (lock.axis != SCROLL_AXIS_Y || totalDx >= totalDy)) cancelRefresh()
                    if (gestures.claimDrag(downHit, event, downX, downY, lock.nodeId != 0)) {
                        if (CANVAS_REFRESH) cancelRefresh()
                        if (LAYOUT_PANS && gestures.hasActivePan) {
                            gestures.startPanVelocity(tracker, event, downHit)
                            downHit = null
                        }
                        cancelActivePress()
                        return true
                    }
                    if (lock.nodeId != 0) {
                        activeScrollId = lock.nodeId
                        activeScrollAxis = lock.axis
                        if (LIST_PLACEMENT && lock.axis == SCROLL_AXIS_Y) {
                            downHit?.let { scene.placements.begin(scene, activeScrollId, it) }
                        }
                    }
                    if (LAYOUT_PANS) downHit?.discardPans()
                    dragging = true
                    cancelActivePress()
                }
                if (draggingScroll) {
                    val node = scene.nodes[activeScrollId]
                    if (node != null) {
                        val horizontal = activeScrollAxis == SCROLL_AXIS_X
                        val distance = if (horizontal) canvasScrollDelta(x, lastX, downX, touchSlop, starting)
                            else canvasScrollDelta(y, lastY, downY, touchSlop, starting)
                        val delta = if (CANVAS_REFRESH && !horizontal) consumeRefresh(node, distance) else distance
                        val prev = if (horizontal) node.scrollX else node.scrollY
                        val limit = if (horizontal) node.maxScrollX else node.maxScrollY
                        val next = (prev - delta / density).coerceIn(0f, limit)
                        if (next != prev) {
                            val report = if (horizontal) node.moveScroll(next, node.scrollY)
                                else node.moveScroll(node.scrollX, next)
                            scrolledLocally(node)
                            if (report) reports.offer(node, force = false)
                            reportVelocity(abs(delta) * 60f)
                            invalidate()
                        } else if (delta > 0 && prev <= 0f || delta < 0 && prev >= limit) {
                            pullEdge(node, horizontal, delta)
                        }
                    }
                }
                lastX = x
                lastY = y
                return true
            }
            MotionEvent.ACTION_UP -> {
                val video = if (EXACT_VIDEO_CONTROLS_ENABLED) downHit?.videoTap else null
                if (draggingScroll) {
                    releaseScroll(owner, index)
                } else if ((video != null || ripple.live()) && shouldFirePressOnUp(
                        dragging = dragging,
                        downTargetId = downTargetId,
                        downTargetGen = downTargetGen,
                        scene = scene,
                        downX = downX,
                        downY = downY,
                        upX = event.x,
                        upY = event.y,
                        touchSlopPx = touchSlop.toFloat(),
                        videoTap = video,
                    )
                ) {
                    if (video != null) {
                        video.tap()
                    } else {
                        ripple.release()
                        onPress(downTargetRev, downTargetId, downTargetGen)
                    }
                } else {
                    cancelActivePress()
                }
                finishTouch()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                cancelActivePress()
                cancelScroll()
                finishTouch()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private val draggingScroll get() = dragging && activeScrollId != 0 && activeScrollAxis != SCROLL_AXIS_NONE
    private val capturedScroll get() = if (draggingScroll) activeScrollId else 0
    private val movingScroll get() = if (fling.running) fling.owner else gestures.autoScrollListId

    private inline fun finishHandoff(endScroll: () -> Unit) {
        if (LAYOUT_PANS) downHit?.discardPans()
        cancelActivePress()
        if (draggingScroll) endScroll()
        finishTouch()
    }

    private fun releaseScroll(owner: Int, index: Int) {
        releaseEdges()
        if (CANVAS_REFRESH && releaseRefresh()) velocityTracker?.clear()
        val node = scene.nodes[activeScrollId]
        val across = activeScrollAxis == SCROLL_AXIS_X
        val velocity = if (index < 0) 0f else velocityTracker?.let {
            it.computeCurrentVelocity(1000, maxFlingVel.toFloat())
            when {
                owner < 0 -> if (across) -it.xVelocity else -it.yVelocity
                across -> -it.getXVelocity(owner)
                else -> -it.getYVelocity(owner)
            }
        } ?: 0f
        if (node == null || !fling.release(node, across, velocity, minFlingVel, downHit)) {
            reportVelocity(0f)
            reports.flush(captured = activeScrollId)
        }
    }

    private fun cancelScroll() {
        finishPlacementDrag()
        val captured = capturedScroll
        activeScrollAxis = SCROLL_AXIS_NONE
        releaseEdges()
        reportVelocity(0f)
        reports.flush(captured = captured)
    }

    internal fun hitTest(xDp: Float, yDp: Float): CanvasHitResult =
        hitTestScene(
            scene,
            renderRootOverride,
            gestures::transformFor,
            xDp,
            yDp,
            nativeViewsEnabled,
            gestures.hiddenReorderRowId,
        )

    fun enableImmediateLiveAnnouncements() = ax.enableImmediateLiveAnnouncements()

    fun syncAccessibilityTrackingBeforeDelta() = ax.syncTrackingBeforeDelta()

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) cancelActivePress()
    }

    fun onSurfaceActivityChanged(active: Boolean) {
        surfaceActive = active
        if (CANVAS_REFRESH) refreshActivity(active)
        if (!active) cancelInteraction()
        if (ExactPredictiveBack.ENABLED && !active) cancelPageMotion()
        ax.onSurfaceActivityChanged(active)
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (visibility != VISIBLE) {
            if (ExactPredictiveBack.ENABLED) cancelPageMotion()
            if (CANVAS_KEYFRAMES) scene.keyframes.detach(this)
            cancelInteraction()
        }
        ax.onSurfaceVisibilityChanged(visibility == VISIBLE)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (ExactPredictiveBack.ENABLED && (w != oldw || h != oldh)) {
            cancelPageMotion()
            pbRender?.discardExitSnapshot()
            if (predictiveBack?.isActive == true) notifyPredictiveBackTransform()
        }
        if ((w != oldw || h != oldh) && w > 0 && h > 0) {
            ax.onVisibilityGeometryChanged()
            if ((EXACT_NATIVE_VIEWS_ENABLED && nativeViewsEnabled) || videoTransformListener != null) {
                post { gestures.onTransformUpdated?.invoke() }
            }
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        if (changed) ax.markGeometryStale()
        if (right > left && bottom > top) {
            ax.onLaidOut()
        }
    }

    override fun onDetachedFromWindow() {
        touchOwner = -1
        if (ExactPredictiveBack.ENABLED) cancelPageMotion(false)
        if (CANVAS_KEYFRAMES) scene.keyframes.detach(this)
        cancelInteraction()
        if (ExactPredictiveBack.ENABLED) cancelPredictiveBackImmediate(clearGestureFence = true)
        ax.detach()
        super.onDetachedFromWindow()
        symbols.clear()
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = ax

    internal fun focusedAccessibilityTarget(): Long = ax.focusedTarget()

    internal fun restoreAccessibilityTarget(packed: Long): Boolean = ax.restoreFocusTarget(packed)

    internal fun exportAccessibilityLiveState(): CanvasAccessibility.SavedLiveTrackingState = ax.exportLiveState()

    internal fun importAccessibilityLiveState(state: CanvasAccessibility.SavedLiveTrackingState?) = ax.importLiveState(state)

    internal data class ScrollAxisLock(val nodeId: Int, val axis: Int)
    internal data class ScrollStepResult(val nextX: Float, val nextY: Float)

    internal companion object {
        internal const val MAX_RENDER_NODE_PX = 4096f
        internal const val PUNCH_SKIP_HIDDEN = -2
        const val SCROLL_AXIS_NONE = 0
        const val SCROLL_AXIS_Y = 1
        const val SCROLL_AXIS_X = 2

        fun exceededTouchSlop(totalDxPx: Float, totalDyPx: Float, touchSlopPx: Float): Boolean =
            totalDxPx * totalDxPx + totalDyPx * totalDyPx > touchSlopPx * touchSlopPx

        fun isRippleTargetLive(scene: SceneState, nodeId: Int, generation: Int, rootOverride: Int = 0): Boolean =
            isCanvasTargetLive(scene, nodeId, generation, rootOverride)

        fun pickScrollAxisLock(
            scene: SceneState, scrollChain: IntArray, fallbackScrollId: Int, totalDxPx: Float, totalDyPx: Float,
        ): ScrollAxisLock = pickCanvasScrollAxisLock(scene, scrollChain, fallbackScrollId, totalDxPx, totalDyPx)

        fun accessibilityScrollAxis(node: SceneNode, forward: Boolean, axis: Int): Int =
            computeCanvasAccessibilityScrollAxis(node, forward, axis)

        fun computeAccessibilityScrollStep(node: SceneNode, forward: Boolean, axis: Int = SCROLL_AXIS_NONE): ScrollStepResult? =
            computeCanvasAccessibilityScrollStep(node, forward, axis)
    }
}
