package exact.android

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.view.ActionMode
import android.view.HapticFeedbackConstants
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.Magnifier
import android.widget.TextView
import exact.modules.exact_clipboard.writeClipboardText
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val CANVAS_SELECTION = true

/** A scene can renew or recycle a node without changing its public id and generation. */
abstract class SelectionNode {
    internal var selectionEpoch = 0
        private set
    internal fun retireSelection() { selectionEpoch++ }
}

internal open class SelectionHit {
    internal var paragraphId = 0
        private set
    internal val hasSelection get() = paragraphId != 0
    internal fun select(node: SceneNode) { paragraphId = node.id }
}

/** Local user-select values live in the upper two style bits. Only a paragraph owns a layout. */
internal fun SceneState.selectionOwner(node: SceneNode): SceneNode? {
    if (node.kind != KIND_TEXT || node.inert || node.isPointerNone) return null
    var current = node
    repeat(nodes.size) {
        if (current.paragraphFlags and 64 != 0) return null
        if (current.paragraphFlags and 32 != 0) return current.takeIf { it.kind == KIND_BOX }
        current = nodes[current.parentId] ?: return null
        if (current.kind != KIND_BOX || current.isPressable || current.inert) return null
    }
    return null
}

/** One controller per active canvas (page or sheet), allocated only on the first eligible touch. */
abstract class SelectionSurface(context: Context) : View(context) {
    private var reader: CanvasSelection? = null

    internal fun queueSelection(scene: SceneState, hit: CanvasHitResult, event: MotionEvent) {
        if (hit.pressableId != 0 || hit.gestures.isNotEmpty()) return
        val selection = reader ?: CanvasSelection(this as ExactCanvasView, scene).also { reader = it }
        selection.queue(hit.paragraphId, event.x, event.y)
    }

    internal fun selectionTouch(event: MotionEvent) = reader?.touch(event) == true
    internal fun validateSelection() = reader?.validate()
    internal fun clearSelection() {
        reader?.clear()
        reader = null
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        reader?.draw(canvas)
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) clearSelection()
    }
}

private class Paragraph(val node: SceneNode, val owner: SceneNode, scene: SceneState, val root: Int, val text: String) {
    private val id = node.id
    private val generation = node.generation
    private val epoch = node.selectionEpoch
    private val ownerGeneration = owner.generation
    private val ownerEpoch = owner.selectionEpoch
    private val session = scene.generation

    fun live(view: ExactCanvasView, scene: SceneState): Boolean =
        root == view.renderRootOverride && session == scene.generation &&
            view.isAttachedToWindow && view.isShown && view.hasWindowFocus() && view.isAnnouncementSurfaceActive() &&
            scene.nodes[id] === node && epoch == node.selectionEpoch && ownerEpoch == owner.selectionEpoch &&
            ownerGeneration == owner.generation && scene.selectionOwner(node) === owner &&
            isCanvasTargetLive(scene, id, generation, root) &&
            (node.children.isNotEmpty() || node.text == text) &&
            node.cachedLayout?.text?.let { text.contentEquals(it) } != false
}

private class SelectionHandle {
    val caret = RectF()
    private var image: Drawable? = null
    private var left: Boolean? = null

    fun place(style: TextView, leading: Boolean, visible: Boolean) {
        if (left != leading) {
            val d = if (leading) style.textSelectHandleLeft else style.textSelectHandleRight
            image = d?.constantState?.newDrawable(style.resources, style.context.theme)?.mutate() ?: d?.mutate()
            left = leading
        }
        val drawable = image ?: return
        if (!visible) {
            drawable.setBounds(0, 0, 0, 0)
            return
        }
        val width = drawable.intrinsicWidth
        val x = (caret.left - width * if (leading) 0.75f else 0.25f).roundToInt()
        val y = caret.bottom.roundToInt()
        drawable.setBounds(x, y, x + width, y + drawable.intrinsicHeight)
    }

    fun near(x: Float, y: Float, slop: Int): Boolean {
        val bounds = image?.bounds ?: return false
        return !bounds.isEmpty && x >= bounds.left - slop && x <= bounds.right + slop &&
            y >= bounds.top - slop && y <= bounds.bottom + slop
    }

    fun draw(canvas: Canvas) = image?.draw(canvas)
}

private class CanvasSelection(private val view: ExactCanvasView, private val scene: SceneState) : ActionMode.Callback2() {
    private val geometry = SelectionGeometry()
    private val appearance by lazy { TextView(view.context) }
    private val ink by lazy { Paint().apply { color = appearance.highlightColor } }
    private val first = SelectionHandle()
    private val last = SelectionHandle()
    private val slop = ViewConfiguration.get(view.context).scaledTouchSlop
    private val density = view.resources.displayMetrics.density
    private var pending: Paragraph? = null
    private var active: Paragraph? = null
    private var range: SelectionRange? = null
    private var mode: ActionMode? = null
    private var drag: SelectionHandle? = null
    private var magnifier: Magnifier? = null
    private var downX = 0f
    private var downY = 0f
    private var dx = 0f
    private var dy = 0f
    private var tap = false
    private val anchor = Rect()
    private val hold = Runnable { begin() }

    fun queue(id: Int, x: Float, y: Float) {
        val node = scene.nodes[id] ?: return
        val owner = scene.selectionOwner(node) ?: return
        val text = node.cachedLayout?.text?.toString() ?: return
        if (text.isBlank()) return
        pending = Paragraph(node, owner, scene, view.renderRootOverride, text)
        downX = x
        downY = y
        view.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
    }

    private fun cancelHold() {
        if (pending != null) view.removeCallbacks(hold)
        pending = null
    }

    private fun begin() {
        val target = pending ?: return
        pending = null
        if (!target.live(view, scene)) return
        val hit = view.hitTest(downX / density, downY / density)
        if (hit.paragraphId != target.node.id || hit.pressableId != 0 || hit.gestures.isNotEmpty()) return
        val layout = target.node.cachedLayout ?: return
        if (!geometry.project(view, scene, target.node)) return
        val index = geometry.offset(layout, downX, downY, strict = true) ?: return
        val word = SelectionRange.word(target.text, index) ?: return
        tap = false
        active = target
        range = word
        if (!refresh()) return
        if (mode == null) mode = view.startActionMode(this, ActionMode.TYPE_FLOATING)
        if (mode == null) clear() else view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        view.invalidate()
    }

    fun validate() {
        if (pending?.live(view, scene) == false) cancelHold()
        if (active?.live(view, scene) == false) clear()
    }

    private fun refresh(): Boolean {
        validate()
        val node = active?.node ?: return false
        val selection = range ?: return false
        val layout = node.cachedLayout ?: return false
        if (!geometry.project(view, scene, node) || !geometry.mark(layout, selection)) {
            clear()
            return false
        }
        val rect = geometry.anchor
        if (scene.coveredByLaterSibling(node.id, rect.left / density, rect.top / density,
                rect.right / density, rect.bottom / density, view::gestureTransform, view.height / density,
                view.renderRootOverride, hiddenReorderRowId = view.hiddenReorderRowId())) {
            clear()
            return false
        }
        val startRtl = geometry.caret(layout, selection.start, true, first.caret)
        val endRtl = geometry.caret(layout, selection.end, false, last.caret)
        first.place(appearance, !startRtl, geometry.visible(first.caret))
        last.place(appearance, endRtl, geometry.visible(last.caret))
        if (anchor != rect) {
            anchor.set(rect)
            mode?.invalidateContentRect()
        }
        return true
    }

    fun draw(canvas: Canvas) {
        if (mode == null || !refresh()) return
        canvas.drawPath(geometry.highlight, ink)
        first.draw(canvas)
        last.draw(canvas)
    }

    fun touch(event: MotionEvent): Boolean {
        val x = event.x
        val y = event.y
        val owned = drag != null
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                cancelHold()
                endDrag()
                downX = x
                downY = y
                if (mode == null || !refresh()) return false
                val start = first.near(x, y, slop)
                val end = last.near(x, y, slop)
                drag = when {
                    start && end -> if (abs(x - first.caret.left) <= abs(x - last.caret.left)) first else last
                    start -> first
                    end -> last
                    else -> null
                }
                tap = drag == null
                val caret = drag?.caret ?: return false
                dx = caret.left - x
                dy = caret.centerY() - y
                view.parent?.requestDisallowInterceptTouchEvent(true)
                mode?.hide(ActionMode.DEFAULT_HIDE_DURATION.toLong())
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (ExactCanvasView.exceededTouchSlop(x - downX, y - downY, slop.toFloat())) {
                    cancelHold()
                    tap = false
                }
                if (owned && refresh()) {
                    val layout = active?.node?.cachedLayout ?: return true
                    val offset = geometry.offset(layout, x + dx, y + dy, strict = false) ?: return true
                    range?.move(drag === first, offset)
                    val glass = magnifier ?: Magnifier.Builder(view).build().also { magnifier = it }
                    glass.show(x + dx, y + dy)
                    view.invalidate()
                }
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                tap = false
                cancelHold()
            }
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_UP -> {
                cancelHold()
                if (tap && event.actionMasked == MotionEvent.ACTION_UP) clear()
                tap = false
                endDrag()
            }
        }
        return owned
    }

    private fun endDrag() {
        if (drag == null) return
        drag = null
        magnifier?.dismiss()
        magnifier = null
        view.parent?.requestDisallowInterceptTouchEvent(false)
        mode?.hide(0)
        mode?.invalidateContentRect()
    }

    fun clear() {
        cancelHold()
        tap = false
        val current = mode
        mode = null
        endDrag()
        range = null
        active = null
        current?.finish()
        if (current != null) view.invalidate()
    }

    override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
        menu.add(0, android.R.id.copy, 0, android.R.string.copy).setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
        menu.add(0, android.R.id.shareText, 1, "Share").setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM)
        menu.add(0, android.R.id.selectAll, 2, android.R.string.selectAll).setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM)
        return true
    }

    override fun onPrepareActionMode(mode: ActionMode, menu: Menu) = false
    override fun onGetContentRect(mode: ActionMode, source: View, outRect: Rect) = outRect.set(anchor)

    override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
        if (mode !== this.mode || !refresh()) return false
        val selected = range ?: return false
        when (item.itemId) {
            android.R.id.selectAll -> {
                selected.all()
                view.invalidate()
                return true
            }
            android.R.id.copy -> writeClipboardText(view.context.getSystemService(ClipboardManager::class.java), selected.selected())
            android.R.id.shareText -> {
                val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, selected.selected())
                view.context.startActivity(Intent.createChooser(share, null))
            }
            else -> return false
        }
        clear()
        return true
    }

    override fun onDestroyActionMode(mode: ActionMode) {
        if (this.mode === mode) {
            this.mode = null
            clear()
            view.invalidate()
        }
    }
}
