package exact.android

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.app.Dialog
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Outline
import android.graphics.Path
import android.graphics.RenderNode
import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.animation.PathInterpolator
import android.widget.EditText
import android.widget.FrameLayout
import exact.android.ExactDialogHost.DialogSpec
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val ROUTE_SHEETS = true

abstract class RouteNode : RefreshNode() {
    internal var sheetLayer = 0
}

private object RouteSheetNative {
    @JvmStatic external fun detents(handle: Long, root: Long): String?
    @JvmStatic external fun resize(
        handle: Long, root: Long, visit: Long, node: Int, generation: Int,
        width: Float, height: Float, bottom: Float, keyboard: Float,
    )
}

/** The visible member of a sheet group owns the window. A pushed member can pop
 * within the group, but must not offer the root's light-dismiss gesture. */
internal fun projectRouteSheets(scene: SceneState, specs: MutableMap<Int, DialogSpec>, order: MutableList<Int>) {
    while (order.isNotEmpty() && specs[order.first()]?.routed == true) specs.remove(order.removeAt(0))
    if (scene.entries.none { it.selected && it.modalGroup != 0 && it.presentation == PRESENTATION_SHEET }) return
    val entries = scene.entries.filter { it.selected && !it.isPlaceholder }
    val top = entries.singleOrNull {
        it.modalGroup != 0 && scene.nodes[it.nodeId]?.isCovered == false
    } ?: return
    val groups = entries.groupBy { it.modalGroup }
    for (group in groups.keys.filter { it != 0 && it.toUInt() <= top.modalGroup.toUInt() }.sortedByDescending { it.toUInt() }) {
        val members = groups.getValue(group)
        val root = members.minBy { it.order }
        val front = members.maxBy { it.order }
        if (front.displayNone) return
        val node = scene.nodes[front.nodeId] ?: return
        if (root.presentation != PRESENTATION_SHEET) {
            if (group != top.modalGroup) node.sheetLayer = -1
            return
        }
        val closedby = when {
            !front.isBackTop || node.isDisabled || node.inert -> 0
            front.visit != root.visit -> 1
            else -> 2
        }
        check(node.id !in specs) { "A route and dialog cannot share a presentation root" }
        node.sheetLayer = 1
        specs[node.id] = DialogSpec(node.id, node.generation, 1, false, closedby, true, "", "",
            emptyList(), root.visit, front.visit, node.inputIdentity(), front.backGuarded)
        order.add(0, node.id)
    }
    // Paint through the navigation cover only for the front page in each visible
    // column. Native views still paint there. Input and accessibility retain the cover.
    val pages = groups[0] ?: return
    for (outlet in pages.groupBy { it.outlet }.values) {
        val split = outlet.any { it.colW > 0f }
        for (column in outlet.groupBy { it.column }.values) {
            val page = column.maxBy { it.order }
            if (!page.displayNone && (!split || page.colW > 0f)) scene.nodes[page.nodeId]?.sheetLayer = -1
        }
    }
}

internal fun sheetStops(words: String, max: Int, foot: Int, fit: Int, density: Float): List<Int> {
    val heights = ArrayList<Int>()
    val stops = words.split(',', ' ', '\t', '\n', '\r').filter { it.isNotEmpty() }
    for ((index, word) in stops.withIndex()) {
        val value = when (word) {
            "large" -> max.toFloat()
            "medium" -> max / 2f + foot
            "fit-content" -> fit.toFloat()
            else -> if (word.endsWith('%')) max * (word.dropLast(1).toFloat() / 100f) + foot
                    else word.toFloat() * density + foot
        }
        val h = value.roundToInt().coerceIn(1, max)
        // A final fit-content is a ceiling, even when the preceding stop is taller.
        if (word == "fit-content" && index == stops.lastIndex) {
            heights.removeAll { h - it <= density * 0.5f }
        }
        if (heights.isEmpty() || h - heights.last() >= density * 0.5f) heights.add(h)
    }
    return heights.ifEmpty { listOf(max) }
}

/** Negative means a fenced Back. Halfway ties prefer the higher stop. */
internal fun sheetDestination(stops: List<Int>, height: Float, velocity: Float, density: Float): Int {
    if (velocity > 500f * density) return stops.indexOfLast { it < height - density }
    if (velocity < -500f * density) return stops.indexOfFirst { it > height + density }
        .takeIf { it >= 0 } ?: stops.lastIndex
    val closest = stops.indices.reversed().minBy { abs(stops[it] - height) }
    return if (height < abs(stops[closest] - height)) -1 else closest
}

internal fun newRouteCard(
    activity: ExactActivity, scene: SceneState, spec: DialogSpec, owner: OwnerGate, handle: () -> Long,
    drain: () -> Unit, canPull: () -> Boolean, close: () -> Unit,
): FrameLayout = RouteCard(activity, scene, spec, owner, handle, drain, canPull, close)

internal fun bindRouteCard(
    card: FrameLayout, backdrop: FrameLayout, dialog: Dialog, fresh: Boolean, update: () -> Unit,
) {
    (card as RouteCard).bind(backdrop, dialog, fresh, update)
}

internal fun applySheetInsets(card: FrameLayout, backdrop: View, insets: WindowInsets) {
    (card as RouteCard).applyInsets(backdrop, insets)
}

internal fun routeSize(card: FrameLayout, node: SceneNode, width: Int, height: Int): Pair<Int, Int>? =
    (card as? RouteCard)?.size(node, width, height)

internal fun cancelSheetPull(card: FrameLayout?) = (card as? RouteCard)?.cancelPull()
internal fun releaseSheetCard(card: FrameLayout?) = (card as? RouteCard)?.release()

internal fun ExactDialogHost.prepareSheetExit(
    page: ExactCanvasView, next: Long, generation: Int, whole: Boolean,
): (() -> Unit)? {
    if (whole || generation != page.scene.generation || !hasOpenDialog()) return null
    val cv = scrollSurface(page) ?: return null
    val card = cv.parent as? RouteCard ?: return null
    return card.captureExit(this, page, cv, next)
}

// Match a single root sheet over one column. A visit alone cannot identify the
// page underneath after an outlet change, tab switch or remount.
internal fun SceneState.sheetLanding(spec: DialogSpec, next: Long): PageStack? {
    if (spec.visit != spec.rootVisit || next == spec.visit) return null
    val rows = entries.filter { it.selected }
    val modal = rows.singleOrNull { it.modalGroup != 0 } ?: return null
    if (modal.visit != spec.visit || modal.nodeId != spec.node || !modal.isBackTop ||
        modal.presentation != PRESENTATION_SHEET || modal.displayNone || modal.isPlaceholder) return null
    val pages = rows.filter { it.modalGroup == 0 }.sortedBy { it.order }
    if (pages.isEmpty() || next != (if (pages.size == 1) -1L else pages.last().visit)) return null
    val front = nodes[pages.last().nodeId] ?: return null
    val owner = if (front.parentId == 0) null else (nodes[front.parentId]?.inputIdentity() ?: return null)
    val visits = pages.mapIndexed { index, row ->
        if (row.order != index || row.colW != 0f || row.column != 0 || row.presentation != 0 ||
            row.outlet != pages.first().outlet || row.isPlaceholder || row.displayNone) return null
        val node = nodes[row.nodeId] ?: return null
        if (node.parentId != front.parentId) return null
        PageVisit(row.visit, node.id, node.generation, node.inputIdentity())
    }
    return PageStack(generation, pages.last().outlet, front.parentId, owner, visits,
        PageBounds(front.x, front.y, front.width, front.height))
}

internal fun SceneState.sheetExitLive(landing: PageStack): Boolean {
    val top = landing.top
    val entry = entryByNode[top.node] ?: return false
    val node = nodes[top.node] ?: return false
    return generation == landing.generation && entry.selected && entry.visit == top.visit &&
        entry.outlet == landing.outlet && entry.modalGroup == 0 && !entry.displayNone &&
        !node.isCovered && node.generation == top.generation && node.inputToken === top.mount &&
        node.parentId == landing.parent && (landing.parent == 0 || nodes[landing.parent]?.inputToken === landing.parentMount)
}

// The dialog shell can outlive its controls only between a matching removal
// and the last visual frame. Every refusal, cancellation and completion closes it once.
internal class SheetExitLease(private val release: () -> Unit) {
    private var dismiss: (() -> Unit)? = null
    private var published = false
    private var finished = false

    fun hold(close: () -> Unit): Boolean {
        if (finished || dismiss != null) return false
        dismiss = close
        return true
    }

    fun publish(valid: Boolean): Boolean {
        if (finished || published) return false
        if (!valid || dismiss == null) {
            finish()
            return false
        }
        published = true
        return true
    }

    fun finish() {
        if (finished) return
        finished = true
        val close = dismiss
        dismiss = null
        try {
            release()
        } finally {
            close?.invoke()
        }
    }
}

internal open class RouteWindows {
    internal var departure: SheetExit? = null
}

internal fun ExactDialogHost.stopSheetExit() {
    departure?.finish()
}

internal fun ExactDialogHost.holdSheetWindow(dialog: Dialog, card: FrameLayout?): Boolean =
    departure?.hold(dialog, card) == true

// Keep the frozen commands in the same window as the original backdrop.
// Dismissing first and repainting on the activity can expose a bare drawer
// or stack two dim layers when the two window surfaces latch independently.
internal class SheetExit(
    private val backdrop: ViewGroup,
    private val capture: DeparturePicture,
    private val dx: Int,
    private val dy: Int,
    private val dim: Float,
    private val host: ExactDialogHost,
    private val page: ExactCanvasView,
    private val landing: PageStack,
) : View(backdrop.context) {
    private val picture get() = capture.picture
    private var progress = 0f
    private val slide = ValueAnimator.ofFloat(0f, 1f)
    private val lease = SheetExitLease {
        if (host.departure === this) host.departure = null
        if (slide.isStarted) slide.cancel()
        if (parent != null) backdrop.overlay.remove(this)
        capture.discard()
    }

    fun hold(dialog: Dialog, card: FrameLayout?): Boolean {
        val window = dialog.window ?: return false
        if (card == null || card.parent !== backdrop || !dialog.isShowing || !backdrop.isAttachedToWindow ||
            host.hasOpenDialog() || !picture.hasDisplayList() || page.scene.pageStack() != landing) return false
        if (!lease.hold { if (dialog.isShowing) dialog.dismiss() }) return false

        // Neither input nor accessibility follows the drawing. Retire the real
        // card now, so a subsequent revision cannot draw into the old window.
        window.addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
        window.decorView.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        dialog.setOnKeyListener(null)
        dialog.setOnShowListener(null)
        dialog.setOnCancelListener(null)
        backdrop.setOnApplyWindowInsetsListener(null)
        backdrop.setOnClickListener(null)
        backdrop.removeView(card)
        return true
    }

    fun finish() = lease.finish()

    fun publish(valid: Boolean) {
        if (!lease.publish(valid && backdrop.isAttachedToWindow && backdrop.isHardwareAccelerated)) return
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        layout(0, 0, backdrop.width, backdrop.height)
        backdrop.overlay.add(this)
        slide.duration = 200L
        slide.interpolator = PathInterpolator(0.3f, 0f, 0.8f, 0.15f)
        slide.addUpdateListener {
            if (!isAttachedToWindow || !page.isShown || backdrop.width != width || backdrop.height != height ||
                host.hasOpenDialog() || !ValueAnimator.areAnimatorsEnabled() || page.ax.isTouchExplorationActive() ||
                !page.isAnnouncementSurfaceActive() || !page.scene.sheetExitLive(landing)) {
                finish()
            } else {
                capture.ripple?.sample(SystemClock.uptimeMillis())
                progress = it.animatedFraction
                backdrop.setBackgroundColor(Color.argb(dim * (1f - progress), 0f, 0f, 0f))
                invalidate()
            }
        }
        slide.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) = finish()
        })
        slide.start()
    }

    override fun onDraw(canvas: Canvas) {
        if (!canvas.isHardwareAccelerated || !picture.hasDisplayList()) return
        canvas.translate(dx.toFloat(), dy + (height - dy) * progress)
        canvas.drawRenderNode(picture)
    }
}

private class RouteCard(
    private val activity: ExactActivity,
    private val scene: SceneState,
    private val spec: DialogSpec,
    private val owner: OwnerGate,
    private val handle: () -> Long,
    private val drain: () -> Unit,
    private val canPull: () -> Boolean,
    private val close: () -> Unit,
) : FieldScrollLayout(activity) {
    private val density get() = resources.displayMetrics.density
    private val slop = ViewConfiguration.get(activity).scaledTouchSlop
    private var words: String? = null
    private var bottom = 0
    private var ime = 0
    private var gotInsets = false
    private var disposed = false
    private var radius = 0f
    private var stops = emptyList<Int>()
    private var lastCap = 0
    private var lastFoot = 0
    private var lastFit = 0
    private var lastIme = 0

    private var stop = 0
    private var update: (() -> Unit)? = null
    private var last: Allocation? = null
    private data class Allocation(val width: Int, val height: Int, val bottom: Int, val keyboard: Int, val scale: Float)

    private var entering: ValueAnimator? = null
    private var animateEntrance = false
    private val boundsChanged = View.OnLayoutChangeListener { _, l, t, r, b, oldL, oldT, oldR, oldB ->
        if (l != oldL || t != oldT || r != oldR || b != oldB) update?.invoke()
    }

    fun bind(backdrop: FrameLayout, dialog: Dialog, fresh: Boolean, refresh: () -> Unit) {
        update = refresh
        animateEntrance = fresh && spec.visit == spec.rootVisit
        visibility = INVISIBLE
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, out: Outline) {
                // A round rect clipped at its original bottom is supported before API 33.
                out.setRoundRect(0, 0, view.width, view.height + radius.roundToInt(), radius)
            }
        }
        backdrop.addOnLayoutChangeListener(boundsChanged)
        dialog.window?.let { window ->
            window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS)
            if (Build.VERSION.SDK_INT < 35) {
                window.statusBarColor = Color.TRANSPARENT
                window.navigationBarColor = Color.TRANSPARENT
            }
            if (Build.VERSION.SDK_INT >= 29) {
                window.isNavigationBarContrastEnforced = false
                window.isStatusBarContrastEnforced = false
            }
            if (Build.VERSION.SDK_INT >= 30) {
                val mask = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                val appearance = activity.window.insetsController?.systemBarsAppearance ?: 0
                window.insetsController?.setSystemBarsAppearance(appearance, mask)
            }
        }
        owner.execute {
            val h = handle()
            if (h == 0L) return@execute
            val raw = RouteSheetNative.detents(h, spec.rootVisit) ?: return@execute
            activity.postOwnerResult {
                if (!disposed && scene.nodes[spec.node]?.inputToken === spec.mount) {
                    words = raw
                    update?.invoke()
                }
            }
        }
    }

    fun applyInsets(backdrop: View, insets: WindowInsets) {
        if (Build.VERSION.SDK_INT >= 30) {
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            backdrop.setPadding(bars.left, bars.top, bars.right, 0)
            bottom = bars.bottom
            ime = insets.getInsets(WindowInsets.Type.ime()).bottom
        } else {
            val cutout = insets.displayCutout
            backdrop.setPadding(
                maxOf(insets.systemWindowInsetLeft, cutout?.safeInsetLeft ?: 0),
                maxOf(insets.systemWindowInsetTop, cutout?.safeInsetTop ?: 0),
                maxOf(insets.systemWindowInsetRight, cutout?.safeInsetRight ?: 0), 0,
            )
            bottom = maxOf(cutout?.safeInsetBottom ?: 0, minOf(insets.stableInsetBottom, insets.systemWindowInsetBottom))
            // The older window is already shortened by ADJUST_RESIZE.
        }
        gotInsets = true
    }

    fun size(node: SceneNode, availableWidth: Int, availableHeight: Int): Pair<Int, Int>? {
        val raw = words ?: return null
        if (disposed || !gotInsets || (parent as? View)?.width == 0) return null
        val w = minOf(availableWidth, (640 * density).roundToInt())
        val cap = availableHeight.coerceAtLeast(1)
        val fit = if ("fit-content" in raw && node.height > 0f) (node.height * density).roundToInt() else cap
        if (lastCap != cap || lastFoot != bottom || lastFit != fit || lastIme != ime ||
            last?.width != w || last?.scale != density) {
            cancelPull(remeasure = false)
            stops = sheetStops(raw, cap, bottom, fit, density)
            lastCap = cap
            lastFoot = bottom
            lastFit = fit
            lastIme = ime
        }
        val h = if (extended) stops.last() else stops[stop.coerceAtMost(stops.lastIndex)]
        val lift = minOf(ime, cap - h)
        val lp = layoutParams as FrameLayout.LayoutParams
        if (lp.bottomMargin != lift) {
            lp.bottomMargin = lift
            layoutParams = lp
        }
        val corner = maxOf(node.radiusTL, node.radiusTR).takeIf { it > 0f } ?: 28f
        if (radius != corner * density) {
            radius = corner * density
            invalidateOutline()
        }
        val allocation = Allocation(w, h, (bottom - lift).coerceIn(0, h), (ime - lift).coerceIn(0, h), density)
        if (last == null) reveal(h)
        if (allocation != last) {
            report(allocation)
            last = allocation
        }
        visibility = VISIBLE
        return w to h
    }

    private fun setReveal(progress: Float, distance: Int) {
        translationY = (1f - progress) * distance
        (parent as? View)?.setBackgroundColor(Color.argb(progress * spec.dim, 0f, 0f, 0f))
    }

    private fun reveal(distance: Int) {
        val cv = (0 until childCount).firstNotNullOfOrNull { getChildAt(it) as? ExactCanvasView }
        if (!animateEntrance || ime > 0 || !ValueAnimator.areAnimatorsEnabled() ||
            cv == null || cv.ax.isTouchExplorationActive() || !cv.isAnnouncementSurfaceActive()) {
            setReveal(1f, distance)
            return
        }
        setReveal(0f, distance)
        val animation = ValueAnimator.ofFloat(0f, 1f)
        entering = animation
        animation.duration = 350L
        animation.interpolator = PathInterpolator(0.05f, 0.7f, 0.1f, 1f)
        animation.addUpdateListener { setReveal(it.animatedFraction, distance) }
        animation.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) {
                entering = null
                setReveal(1f, distance)
            }
        })
        animation.start()
    }

    fun captureExit(host: ExactDialogHost, page: ExactCanvasView, cv: ExactCanvasView, next: Long): (() -> Unit)? {
        if (next == spec.visit || disposed || entering != null || settling || touch?.captured == true || ime > 0 ||
            !isShown || !isHardwareAccelerated || translationX != 0f || translationY != 0f ||
            scaleX != 1f || scaleY != 1f || width !in 1..ExactCanvasView.MAX_RENDER_NODE_PX.toInt() ||
            height !in 1..ExactCanvasView.MAX_RENDER_NODE_PX.toInt() || !cv.isAnnouncementSurfaceActive() ||
            !ValueAnimator.areAnimatorsEnabled() || cv.ax.isTouchExplorationActive()) return null
        val node = scene.nodes[spec.node] ?: return null
        if (node.inputToken !== spec.mount || node.generation != spec.generation ||
            ExactPredictiveBack.anyHasEditableDescendant(scene, intArrayOf(node.id)) ||
            (cv.videoSpecAncestorCheck ?: cv.videoAncestorCheck)?.invoke(node.id) == true ||
            (cv.nativeViewSpecAncestorCheck ?: cv.nativeViewAncestorCheck)?.invoke(node.id) == true) return null
        val landing = scene.sheetLanding(spec, next) ?: return null
        val backdrop = parent as? ViewGroup ?: return null
        if (!backdrop.isAttachedToWindow || backdrop.width <= 0 || backdrop.height <= 0) return null
        val picture = RenderNode("route-sheet-exit")
        picture.setPosition(0, 0, width, height)
        val capture = DeparturePicture(picture)
        capture.record(cv) { rec ->
            // Record only this sheet's canvas commands while the old mount is still live.
            rec.clipPath(Path().apply {
                addRoundRect(0f, 0f, width.toFloat(), height + radius, radius, radius, Path.Direction.CW)
            })
            background?.draw(rec)
            cv.drawNodeBody(rec, node, width.toFloat(), height.toFloat(), childrenCanCache = false, suppressVideoPunch = true)
        }
        val size = backdrop.width to backdrop.height
        val exit = SheetExit(backdrop, capture, left, top, spec.dim, host, page, landing)
        host.stopSheetExit()
        host.departure = exit
        return {
            exit.publish(disposed && !host.hasOpenDialog() && picture.hasDisplayList() &&
                scene.pageStack() == landing && scene.backTopVisit() == next &&
                backdrop.width == size.first && backdrop.height == size.second &&
                !activity.isFinishing && !activity.isDestroyed)
        }
    }

    private fun report(box: Allocation) {
        owner.execute {
            val h = handle()
            if (h == 0L) return@execute
            RouteSheetNative.resize(h, spec.rootVisit, spec.visit, spec.node, spec.generation, box.width / box.scale,
                box.height / box.scale, box.bottom / box.scale, box.keyboard / box.scale)
            drain()
        }
    }

    fun release() {
        if (disposed) return
        disposed = true
        (parent as? View)?.removeOnLayoutChangeListener(boundsChanged)
        update = null
        cancelPull()
        if (last != null) report(Allocation(0, 0, 0, 0, 1f))
    }

    private var touch: Contact? = null
    private var extended = false
    private var settling = false
    private class Contact(val x: Float, val y: Float, val start: Int, val hit: CanvasHitResult) {
        val speed: VelocityTracker = VelocityTracker.obtain()
        var captured = false
        fun sample(e: MotionEvent) {
            val raw = MotionEvent.obtain(e)
            raw.offsetLocation(e.rawX - e.x, e.rawY - e.y)
            speed.addMovement(raw)
            raw.recycle()
        }
    }

    private fun arm(e: MotionEvent) {
        if (entering != null) return
        cancelPull()
        if (!canPull() || stops.isEmpty() || ime > 0 || disposed) return
        for (i in 0 until childCount) {
            val editor = getChildAt(i) as? EditText ?: continue
            if (editor.visibility == VISIBLE && e.x >= editor.x && e.x <= editor.x + editor.width &&
                e.y >= editor.y && e.y <= editor.y + editor.height) return
        }
        val canvas = (0 until childCount).firstNotNullOfOrNull { getChildAt(it) as? ExactCanvasView } ?: return
        val hit = canvas.hitTest(e.x / density, e.y / density)
        if (hit.nativeViewId != 0 || hit.gestures.isNotEmpty() || (LAYOUT_PANS && hit.hasPan) ||
            (CANVAS_REFRESH && hit.scrollables.any { scene.nodes[it]?.hasPullHandler == true })) return
        touch = Contact(e.rawX, e.rawY, height, hit).also { it.sample(e) }
    }

    private fun move(e: MotionEvent): Boolean {
        val down = touch ?: return false
        if (!canPull() || e.pointerCount != 1 || scene.nodes[spec.node]?.inputToken !== spec.mount ||
            down.hit.scrollables.any { !down.hit.live(scene, it) || scene.isHiddenByCoverOrInert(it, spec.node) }) {
            cancelPull()
            return false
        }
        down.sample(e)
        val x = abs(e.rawX - down.x)
        val y = e.rawY - down.y
        if (!down.captured) {
            if (maxOf(x, abs(y)) <= slop) return false
            if (x >= abs(y) || (y < 0 && down.start >= stops.last()) ||
                (y > 0 && down.hit.scrollables.any { (scene.nodes[it]?.scrollY ?: 0f) > 0f })) {
                cancelPull()
                return false
            }
            down.captured = true
            extended = down.start < stops.last()
            if (extended) {
                update?.invoke()
                if (touch !== down) return false
            }
        }
        val shown = (down.start - y).coerceIn(0f, stops.last().toFloat())
        translationY = stops.last() - shown
        return true
    }

    private fun up(e: MotionEvent) {
        val down = touch ?: return
        if (!down.captured || !move(e)) {
            cancelPull()
            return
        }
        down.speed.computeCurrentVelocity(1000)
        val next = sheetDestination(stops, stops.last() - translationY, down.speed.yVelocity, density)
        down.speed.recycle()
        touch = null
        if (next < 0) close() else stop = next
        if (disposed) return
        extended = true
        val to = stops.last() - stops[stop.coerceAtMost(stops.lastIndex)]
        if (!ValueAnimator.areAnimatorsEnabled()) {
            cancelPull()
            return
        }
        settling = true
        animate().translationY(to.toFloat()).setDuration(300L)
            .setInterpolator(PathInterpolator(0.05f, 0.7f, 0.1f, 1f)).withEndAction {
                settling = false
                cancelPull()
            }.start()
    }

    fun cancelPull(remeasure: Boolean = true) {
        entering?.cancel()
        val owned = settling || touch?.captured == true || extended
        if (settling) {
            settling = false
            animate().cancel()
        }
        touch?.speed?.recycle()
        touch = null
        if (owned) translationY = 0f
        if (extended) {
            extended = false
            if (remeasure) update?.invoke()
        }
    }

    override fun onDetachedFromWindow() {
        release()
        super.onDetachedFromWindow()
    }

    override fun requestDisallowInterceptTouchEvent(disallowIntercept: Boolean) {
        if (disallowIntercept && touch?.captured == false) cancelPull()
        super.requestDisallowInterceptTouchEvent(disallowIntercept)
    }

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> arm(event)
            MotionEvent.ACTION_MOVE -> return move(event)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> cancelPull()
        }
        return false
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> move(event)
            MotionEvent.ACTION_UP -> up(event)
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> cancelPull()
        }
        return true
    }
}
