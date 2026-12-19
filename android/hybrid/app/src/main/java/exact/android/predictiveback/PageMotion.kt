package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.RenderNode
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import kotlin.math.ceil

private object StackNative {
    @JvmStatic external fun backTop(handle: Long): Long
}

// Read on the owner immediately after takeDelta. This is only a capture hint.
// The decoded, successfully published ENTR rows decide what plays on the UI thread.
internal fun stackBackTop(handle: Long) = StackNative.backTop(handle)

abstract class StackSurface(context: Context) : RefreshSurface(context) {
    internal var pageCapture: DeparturePicture? = null
    internal val recordingPage get() = pageCapture != null
    internal var pageArtwork: ((Canvas, SceneNode) -> Unit)? = null
    internal var departure: PageDeparture? = null
    internal var pageShift: PageShift? = null
    internal var swallowingPageTouch = false
}

internal class PageDeparture(val stack: PageStack, val nextBackTop: Long, picture: RenderNode) : DeparturePicture(picture)

internal open class DeparturePicture(val picture: RenderNode) {
    var ripple: DepartureRipple? = null

    inline fun record(view: ExactCanvasView, draw: (Canvas) -> Unit) {
        val canvas = picture.beginRecording(picture.width, picture.height)
        val previous = view.pageCapture
        view.pageCapture = this
        try {
            draw(canvas)
        } finally {
            view.pageCapture = previous
            picture.endRecording()
        }
    }

    fun discard() {
        ripple?.layer?.discardDisplayList()
        ripple = null
        picture.discardDisplayList()
    }
}

// Keep the pressed node's clip, order and local transform on the page.
// Only the wave's display properties advance after the input is cancelled.
internal class DepartureRipple(
    val layer: RenderNode,
    private val wave: MaterialRipple,
    private val width: Float,
    private val height: Float,
) {
    fun sample(now: Long) {
        val p = wave.progress(now)
        val radius = 0.5f * layer.width
        val scale = wave.reach(width, height, p) / radius
        layer.scaleX = scale
        layer.scaleY = scale
        layer.translationX = wave.centre(wave.touchX, width, p) - radius
        layer.translationY = wave.centre(wave.touchY, height, p) - radius
        layer.alpha = wave.alpha(p)
    }
}

internal fun ExactCanvasView.recordPageRipple(canvas: Canvas, wave: MaterialRipple, width: Float, height: Float) {
    val page = pageCapture ?: return
    if (page.ripple != null) return
    val side = ceil(minOf(width, height)).toInt().coerceIn(1, ExactCanvasView.MAX_RENDER_NODE_PX.toInt())
    val layer = RenderNode("page-ripple")
    layer.setPosition(0, 0, side, side)
    layer.setHasOverlappingRendering(false)
    val brush = layer.beginRecording(side, side)
    try {
        val radius = 0.5f * side
        brush.translate(radius, radius)
        brush.scale(radius, radius)
        wave.drawUnit(brush, 1f)
    } finally {
        layer.endRecording()
    }
    val ripple = DepartureRipple(layer, wave, width, height)
    ripple.sample(SystemClock.uptimeMillis())
    page.ripple = ripple
    canvas.drawRenderNode(layer)
}

internal class PageShift(
    val view: ExactCanvasView,
    val stack: PageStack,
    val pose: PagePose,
    private val old: PageDeparture,
    private val start: Long,
) : Runnable {
    private val picture get() = old.picture

    // The parent display list must never contain an old, translated copy of this page.
    val branch = ExactPredictiveBack.collectPreviewBypassIds(view.scene, stack.top.node, SceneNode.EMPTY_INTS)

    override fun run() {
        if (view.pageShift !== this) return
        val now = SystemClock.uptimeMillis()
        if (!view.canMovePage() || !pose.sample(now - start) ||
            (pose.departureAlpha > 0f && !picture.hasDisplayList())) {
            view.cancelPageMotion()
            return
        }
        if (pose.departureAlpha <= 0f && picture.hasDisplayList()) old.discard()
        else old.ripple?.sample(now)
        view.layoutFrame()
        view.postOnAnimation(this)
    }

    fun paint(canvas: Canvas, x: Float, y: Float) {
        if (pose.departureAlpha <= 0f || !picture.hasDisplayList()) return
        val save = canvas.save()
        try {
            canvas.translate(x, y)
            canvas.clipRect(0, 0, picture.width, picture.height)
            canvas.translate(pose.departureX * view.resources.displayMetrics.density, 0f)
            picture.alpha = pose.departureAlpha
            canvas.drawRenderNode(picture)
        } finally {
            canvas.restoreToCount(save)
        }
    }

    fun release() {
        view.removeCallbacks(this)
        old.discard()
        view.scene.markEnclosingRowDirty(stack.top.node)
    }
}

private fun ExactCanvasView.canMovePage(exitSign: Int = 0): Boolean =
    renderRootOverride == 0 && surfaceActive && isAttachedToWindow && isHardwareAccelerated && isShown &&
        width > 0 && height > 0 && isAnnouncementSurfaceActive() &&
        (exitSign != 0 || predictiveBack?.ownsPageMotion != true) &&
        !ExactPredictiveBack.isReducedMotion() &&
        !ax.isTouchExplorationActive()

private fun ExactCanvasView.supportsPage(stack: PageStack): Boolean {
    val id = stack.top.node
    val density = resources.displayMetrics.density
    val w = stack.box.width * density
    val h = stack.box.height * density
    val limit = ExactCanvasView.MAX_RENDER_NODE_PX
    if (w !in 1f..limit || h !in 1f..limit || hiddenReorderRowId() != 0) return false
    // A video surface or editable overlay cannot be carried by a canvas picture.
    // Native widgets can remain live on arrival and use the shared display pose.
    return (videoSpecAncestorCheck ?: videoAncestorCheck)?.invoke(id) != true
}

private fun ExactCanvasView.hasPageTransform(id: Int): Boolean {
    val state = gestureTransform(id) ?: return false
    return state.hasNonIdentity() || !state.heightOverride.isNaN()
}

internal fun ExactCanvasView.beforePageChange(nextBackTop: Long, generation: Int, whole: Boolean) {
    if (whole || generation != scene.generation) {
        cancelPageMotion(false)
        return
    }
    if (scene.backTopVisit() == nextBackTop) return
    // A second page change starts at the current page's rest pose.
    cancelPageMotion()
    val exitSign = predictiveBack?.hiddenExitSign(scene.backTopVisit()) ?: 0
    if (!canMovePage(exitSign)) return
    val stack = scene.pageStack() ?: return
    val node = scene.nodes[stack.top.node] ?: return
    if (!supportsPage(stack) || hasPageTransform(node.id)) return
    val density = resources.displayMetrics.density
    val w = stack.box.width * density
    val h = stack.box.height * density
    val picture = RenderNode("page-departure")
    picture.setPosition(0, 0, ceil(w).toInt(), ceil(h).toInt())
    val candidate = PageDeparture(stack, nextBackTop, picture)
    candidate.record(this) { recording ->
        // Keep just the canvas commands, with ordinary child caching and underlay
        // punches disabled. Never read back a window, Android View or surface.
        drawNodeBody(recording, node, w, h, childrenCanCache = false, suppressVideoPunch = true)
    }
    if (picture.hasDisplayList()) departure = candidate else candidate.discard()
}

internal fun ExactCanvasView.afterPageChange(dialog: Boolean) {
    val old = departure
    val live = pageShift
    if (old == null && live == null) return
    val exitSign = old?.let { predictiveBack?.hiddenExitSign(it.stack.top.visit) } ?: 0
    if (dialog || !canMovePage(exitSign)) {
        cancelPageMotion()
        return
    }
    val stack = scene.pageStack()
    if (stack == null || !supportsPage(stack)) {
        cancelPageMotion()
        return
    }
    if (old == null) {
        if (live?.stack != stack) cancelPageMotion()
        return
    }
    val direction = old.stack.directionTo(stack)
    if (direction == 0 || (exitSign != 0 && direction != -1) ||
        old.nextBackTop != scene.backTopVisit() ||
        hasPageTransform(stack.top.node)) {
        cancelPageMotion()
        return
    }
    departure = null
    cancelInteraction()
    scene.markEnclosingRowDirty(stack.top.node)
    val pose = PagePose(direction, layoutDirection == View.LAYOUT_DIRECTION_RTL,
        exitSign * stack.box.width * 0.1f)
    val shift = PageShift(this, stack, pose, old, SystemClock.uptimeMillis())
    pageShift = shift
    layoutFrame()
    postOnAnimation(shift)
}

internal fun ExactCanvasView.cancelPageMotion(publish: Boolean = true): Boolean {
    departure?.discard()
    departure = null
    val current = pageShift ?: return false
    pageShift = null
    current.release()
    ax.markGeometryStale()
    if (publish && isAttachedToWindow) layoutFrame()
    return true
}

internal fun ExactCanvasView.pageTransform(id: Int, base: GestureController.TransformState?): GestureController.TransformState? {
    val shift = pageShift ?: return base
    return if (id == shift.stack.top.node) shift.pose.arrival else base
}

internal fun ExactCanvasView.drawDeparture(canvas: Canvas, id: Int, x: Float, y: Float): Boolean {
    val shift = pageShift ?: return false
    if (id != shift.stack.top.node || shift.pose.arrival.opacity > 0f) return false
    if (!canvas.isHardwareAccelerated) return false
    shift.paint(canvas, x, y)
    return true
}

// The live incoming page paints first for this exit. The page and its
// enclosing rows bypass the normal cache while the picture is in use.
internal fun ExactCanvasView.drawPopExit(canvas: Canvas, id: Int, x: Float, y: Float) {
    val shift = pageShift ?: return
    if (id == shift.stack.top.node && shift.pose.popExit && canvas.isHardwareAccelerated) {
        shift.paint(canvas, x, y)
    }
}

internal fun ExactCanvasView.pageRoot() = pageShift?.stack?.top?.node ?: 0
internal fun ExactCanvasView.bypassPageCache(id: Int) = recordingPage || pageShift?.branch?.contains(id) == true

// A contact acquired on the departure picture never becomes a tap on the
// arriving page, even if the animation finishes while the finger is down.
internal fun ExactCanvasView.ignoreDepartureTouch(event: MotionEvent): Boolean {
    val action = event.actionMasked
    if (action == MotionEvent.ACTION_DOWN) {
        val shift = pageShift
        swallowingPageTouch = shift != null && (shift.pose.popExit || shift.pose.arrival.opacity == 0f) &&
            shift.stack.containsContact(scene, resources.displayMetrics.density, event.x, event.y)
    }
    if (!swallowingPageTouch) return false
    if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) swallowingPageTouch = false
    return true
}
