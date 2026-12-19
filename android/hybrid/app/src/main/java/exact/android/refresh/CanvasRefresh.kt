package exact.android

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.os.Build
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import java.nio.ByteBuffer

internal const val CANVAS_REFRESH = true
// NativeEvent.Refresh, scene/tables/scene.json
internal const val REFRESH_EVENT = 28
internal const val REFRESH_ACTION = 0x7f0a0001 // Application action, outside Android's standard action ids.
private const val EXRF = 0x46525845

abstract class RefreshNode : PressNode() {
    internal var refresh: RefreshRow? = null
    internal fun retireRefresh() { refresh = null }
}

internal class RefreshRow(val generation: Int) {
    var flags = 0
    var pending: Any? = null
    var indicator: RefreshIndicator? = null
    val spinning get() = flags and 1 != 0 || pending != null
    val hasHandler get() = flags and 2 != 0
}

internal val SceneNode.hasPullHandler: Boolean get() =
    kind == KIND_SCROLL && isScrollable && !isDisabled && !inert && !isPointerNone &&
        refresh?.let { it.generation == generation && it.hasHandler } == true

internal val SceneNode.canPull: Boolean get() = hasPullHandler && refresh?.spinning == false

// Whole theme snapshots rebuild the node pool. Preserve the row identity only for surviving mounts.
internal fun SceneState.keepRefresh(removed: IntArray): Map<Int, RefreshRow> {
    val saved = HashMap<Int, RefreshRow>()
    for (id in scrollableIds) nodes[id]?.refresh?.let { saved[id] = it }
    for (id in removed) saved.remove(id)
    for (id in renewed) saved.remove(id)
    return saved
}

internal fun SceneState.readRefresh(
    buf: ByteBuffer,
    saved: Map<Int, RefreshRow>?,
    changes: MutableMap<Int, Int>?,
) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != EXRF) return
    buf.int
    check(buf.remaining() >= 4) { "truncated EXRF count" }
    val count = buf.int
    check(count in 1..minOf(scrollableIds.size, buf.remaining() / 12)) { "invalid EXRF count $count" }
    val seen = HashSet<Int>(count)
    repeat(count) {
        val id = buf.int
        val gen = buf.int
        val flags = buf.int
        val node = nodes[id]
        check(node != null && node.isScrollable && node.kind == KIND_SCROLL && node.generation == gen &&
            flags in 0..3 && seen.add(id)) { "invalid EXRF row for $id generation $gen flags $flags" }
        val retained = node.refresh ?: saved?.get(id)
        val row = retained?.takeIf { it.generation == gen } ?: RefreshRow(gen)
        val wasSpinning = row.spinning
        val hadHandler = row.hasHandler
        row.flags = flags
        // Once busy is authoritative, a later idle row ends it even before the delivery receipt.
        if (flags != 2) row.pending = null
        node.refresh = row
        if (changes != null && (wasSpinning != row.spinning || hadHandler != row.hasHandler)) {
            val bits = if (wasSpinning != row.spinning) AX_CHANGE_VALUE else AX_CHANGE_STATE
            changes[id] = (changes[id] ?: 0) or bits
        }
    }
}

private class Contact(
    val hit: CanvasHitResult,
    val index: Int,
    val row: RefreshRow,
    val root: Int,
    var distance: Float = 0f,
)

/** Touch and TalkBack share one input and one settlement per displayed owner. */
abstract class RefreshSurface(context: Context) : KeyframeSurface(context) {
    private lateinit var scene: SceneState
    private lateinit var send: (Long, Int, Int, Int, String) -> Unit
    private val view get() = this as ExactCanvasView
    private var contact: Contact? = null
    private var active = true
    private var painter: RefreshPainter? = null

    internal fun bindRefresh(scene: SceneState, send: (Long, Int, Int, Int, String) -> Unit) {
        this.scene = scene
        this.send = send
    }

    private fun available() = active && isAttachedToWindow && isShown && windowVisibility == VISIBLE &&
        hasWindowFocus() && view.isAnnouncementSurfaceActive()

    private fun live(node: SceneNode): Boolean = available() && scene.nodes[node.id] === node &&
        node.canPull && isCanvasTargetLive(scene, node.id, node.generation, view.renderRootOverride)

    internal fun captureRefresh(hit: CanvasHitResult) {
        cancelRefresh()
        for (i in hit.scrollables.indices) {
            val node = hit.scrollerAt(i, scene, ExactCanvasView.SCROLL_AXIS_Y) ?: continue
            val row = node.refresh ?: continue
            if (!row.hasHandler) continue
            if (live(node)) contact = Contact(hit, i, row, view.renderRootOverride)
            return
        }
    }

    internal fun validateRefresh() {
        val pull = contact ?: return
        val node = pull.hit.scrollerAt(pull.index, scene, ExactCanvasView.SCROLL_AXIS_Y)
        if (node == null || node.refresh !== pull.row || pull.root != view.renderRootOverride || !live(node)) {
            cancelRefresh()
        }
    }

    internal fun refreshActivity(active: Boolean) {
        this.active = active
        if (!active) cancelRefresh() else invalidate()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) cancelRefresh() else invalidate()
    }

    internal fun cancelRefresh() {
        val pull = contact ?: return
        contact = null
        if (pull.distance > 0f) {
            pull.row.indicator?.release()
            invalidate()
        }
    }

    // Consume only the vertical distance left after ordinary scrolling. Reversal
    // unwinds the pull first, then returns the remaining pixels to scroll physics.
    internal fun consumeRefresh(node: SceneNode, dy: Float): Float {
        val pull = contact ?: return dy
        val dp = resources.displayMetrics.density
        val delta = dy / dp
        if (delta <= 0f && pull.distance == 0f || delta in 0f..node.scrollY) return dy
        validateRefresh()
        if (contact == null || !delta.isFinite()) return dy
        var remainder = delta
        if (delta > 0f) {
            for (i in pull.hit.scrollables.indices) {
                val owner = pull.hit.scrollerAt(i, scene, ExactCanvasView.SCROLL_AXIS_Y) ?: continue
                val used = minOf(owner.scrollY, remainder)
                if (used > 0f) {
                    view.applyScroll(owner, ExactCanvasView.ScrollStepResult(owner.scrollX, owner.scrollY - used), false)
                    remainder -= used
                    if (remainder <= 0f) return 0f
                }
            }
        }
        val next = pull.distance + remainder
        pull.distance = next.coerceAtLeast(0f)
        val row = pull.row
        val indicator = row.indicator ?: RefreshIndicator().also { row.indicator = it }
        indicator.pull(pull.distance)
        invalidate()
        return next.coerceAtMost(0f) * dp
    }

    internal fun releaseRefresh(): Boolean {
        val pull = contact ?: return false
        cancelRefresh()
        if (pull.distance <= 0f) return false
        val node = pull.hit.scrollerAt(pull.index, scene, ExactCanvasView.SCROLL_AXIS_Y)
        if (pull.distance >= REFRESH_DRAG_DP && node?.refresh === pull.row &&
            view.renderRootOverride == pull.root && pull.hit.scrollables.indices.none {
                (pull.hit.scrollerAt(it, scene, ExactCanvasView.SCROLL_AXIS_Y)?.scrollY ?: 0f) > 0f
            }
        ) requestRefresh(node)
        return true
    }

    internal fun requestRefresh(node: SceneNode): Boolean {
        val row = node.refresh ?: return false
        if (!live(node)) return false
        cancelRefresh()
        row.pending = Any()
        pendingChanged(node.id)
        send(scene.revision, node.id, node.generation, REFRESH_EVENT, "")
        return true
    }

    // A rejected input or a handler without a state write can settle without a scene update.
    private fun pendingChanged(id: Int) {
        invalidate()
        if (available()) view.ax.emitStateChangeEvents(mapOf(id to AX_CHANGE_VALUE))
    }

    // Capture the request on the UI thread, before the owner hop. Only the
    // receipt for this request can end its provisional state. The table owns busy.
    internal fun refreshSettlement(id: Int): (() -> Unit)? {
        val row = scene.nodes[id]?.refresh ?: return null
        val request = row.pending ?: return null
        return {
            if (row.pending === request) {
                row.pending = null
                if (scene.nodes[id]?.refresh === row) pendingChanged(id)
            }
        }
    }

    internal fun describeRefresh(node: SceneNode, info: AccessibilityNodeInfo) {
        val row = node.refresh ?: return
        if (row.spinning) {
            if (Build.VERSION.SDK_INT >= 30) {
                info.stateDescription = "Refreshing"
            } else {
                val label = info.contentDescription
                info.contentDescription = if (label.isNullOrBlank()) "Refreshing" else "$label, Refreshing"
            }
        } else if (live(node)) {
            info.addAction(AccessibilityNodeInfo.AccessibilityAction(REFRESH_ACTION, "Refresh"))
        }
    }

    internal fun drawRefresh(c: Canvas, node: SceneNode, w: Float, h: Float, theme: ExactThemeState, dark: Boolean) {
        val row = node.refresh ?: return
        val spinning = row.spinning
        val indicator = row.indicator ?: if (spinning) RefreshIndicator().also { row.indicator = it } else return
        val animate = available() && ValueAnimator.areAnimatorsEnabled()
        val now = SystemClock.uptimeMillis()
        val moving = indicator.sample(now, spinning, animate)
        if (indicator.fraction > 0f) {
            val paint = painter ?: RefreshPainter(resources.displayMetrics.density).also { painter = it }
            paint.draw(c, w, h, theme, dark, indicator, now, animate)
        } else if (!moving && !indicator.pulling) {
            row.indicator = null
        }
        if (moving) postInvalidateOnAnimation()
    }
}
