package exact.android

import android.content.Context
import android.graphics.Matrix
import android.view.InputDevice
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.EditText
import android.widget.FrameLayout
import kotlin.math.abs
import kotlin.math.roundToInt

// Remember each viewport for this focus only. A scroll report or edit with the
// same geometry must leave the user's offset alone.
internal class FieldFocus(private val id: Int, private val generation: Int) {
    private var revision = -1L
    private val heights = HashMap<Int, Pair<Int, Float>>(2)

    inline fun reveal(scene: SceneState, root: Int, scroll: (SceneNode, Float) -> Unit): Boolean {
        if (revision == scene.revision) return false
        revision = scene.revision
        val field = scene.nodes[id] ?: return false
        if (!field.isEditable || field.isDisabled || field.width <= 0f || field.height <= 0f ||
            !isCanvasTargetLive(scene, id, generation, root)
        ) return false
        var node = field
        var top = 0f
        var moved = false
        while (node.id != root) {
            top += node.y + scene.transforms.dy(node)
            node = scene.nodes[node.parentId] ?: break
            if (!node.isScrollable) continue
            val seen = heights[node.id]
            if (seen?.first != node.generation || seen.second != node.height) {
                heights[node.id] = node.generation to node.height
                if (node.canScrollY && node.height > 0f && !node.inert) {
                    val space = (node.height - field.height).coerceAtLeast(0f)
                    val y = node.scrollY.coerceIn(top - space, top).coerceIn(0f, node.maxScrollY)
                    if (y != node.scrollY) {
                        scroll(node, y)
                        moved = true
                    }
                }
            }
            top -= node.scrollY
        }
        return moved
    }
}

internal fun EditText.acceptsFieldDown(x: Float, y: Float) =
    alpha > 0f && clipBounds?.contains(x.toInt(), y.toInt()) != false

// Keep the stream on the common parent once the canvas takes it. Scrolling can
// move the original editor under a footer and remove it before the finger lifts.
internal open class FieldScrollLayout(context: Context) : FrameLayout(context) {
    // A policy change on a wrapper can invalidate the original DOWN even
    // when the wrapper is neither a scroller nor a pan target.
    private class Target(node: SceneNode) {
        val id = node.id
        val generation = node.generation
        private val parent = node.parentId
        private val token = node.inputIdentity()
        private val mountedAt = node.mountedAt
        private val inert = node.inert
        private val gesture = node.gestureSpec
        private val policy = node.motion?.policy ?: 0
        private val disabled = node.isDisabled
        private val pointerNone = node.isPointerNone
        private val kind = node.motion?.kind ?: 0
        private val depth = node.motion?.depth ?: 0
        private val reorder = node.isReorderHandle
        private val handleDisabled = node.reorderHandleDisabled
        private val row = node.reorderRowNode
        private val list = node.reorderListNode

        fun matches(node: SceneNode?) = node != null && node.generation == generation &&
            node.inputToken === token && node.mountedAt == mountedAt && node.parentId == parent &&
            node.inert == inert && node.gestureSpec == gesture && (node.motion?.policy ?: 0) == policy &&
            node.isDisabled == disabled && node.isPointerNone == pointerNone &&
            (node.motion?.kind ?: 0) == kind && (node.motion?.depth ?: 0) == depth &&
            node.isReorderHandle == reorder && node.reorderHandleDisabled == handleDisabled &&
            node.reorderRowNode == row && node.reorderListNode == list
    }

    fun hitsEditor(x: Float, y: Float): Boolean {
        for (i in 0 until childCount) {
            val editor = getChildAt(i) as? EditText ?: continue
            if (editor.visibility != VISIBLE) continue
            var localX = x - editor.left
            var localY = y - editor.top
            if (!editor.matrix.isIdentity) {
                val inverse = Matrix()
                if (!editor.matrix.invert(inverse)) continue
                val point = floatArrayOf(localX, localY)
                inverse.mapPoints(point)
                localX = point[0]
                localY = point[1]
            }
            if (localX >= 0f && localY >= 0f && localX < editor.width && localY < editor.height &&
                editor.acceptsFieldDown(localX, localY)
            ) return true
        }
        return false
    }

    private class Contact(
        val edit: EditText,
        val scene: SceneState,
        val canvas: ExactCanvasView,
        private val path: List<Target>,
        val hit: CanvasHitResult,
        event: MotionEvent,
    ) {
        val root = canvas.renderRootOverride
        private val document = scene.generation
        private val editor = path.first()
        // Capture the original pointer and screen sample before the sheet moves.
        val down = MotionEvent.obtain(event).apply {
            val point = floatArrayOf(x, y)
            edit.matrix.mapPoints(point)
            setLocation(point[0] + (edit.left - canvas.left), point[1] + (edit.top - canvas.top))
        }
        var scrolling = false

        fun current() = root == canvas.renderRootOverride && document == scene.generation &&
            path.all { it.matches(scene.nodes[it.id]) } &&
            isCanvasTargetLive(scene, editor.id, editor.generation, root)

        fun canHandOff(dx: Float, dy: Float, pan: Boolean): Boolean {
            if (edit.canScrollVertically(if (dy < 0) 1 else -1) || !current()) return false
            if (pan) return true
            val lock = hit.choose(scene, dx, abs(dy))
            return lock.axis == ExactCanvasView.SCROLL_AXIS_Y && scene.nodes[lock.nodeId]?.canScrollY == true
        }
    }

    private var contact: Contact? = null
        set(value) {
            field?.down?.recycle()
            field = value
        }

    // While the editor owns the stream, the canvas cannot refresh its saved DOWN.
    fun refreshPendingContact() {
        val c = contact ?: return
        if (c.scrolling) return
        if (c.edit.parent !== this || !c.current() || !c.hit.refreshScrollers(c.scene)) {
            contact = null
        } else if (LAYOUT_PANS) {
            c.hit.refreshPans(c.scene, c.root)
        }
    }

    fun watch(edit: EditText, id: Int, scene: SceneState, canvas: ExactCanvasView) {
        edit.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN && event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN) &&
                (LAYOUT_PANS || scene.scrollableIds.isNotEmpty())
            ) {
                val field = scene.nodes[id] ?: return@setOnTouchListener false
                val hit = CanvasHitResult(rootOverride = canvas.renderRootOverride)
                var node = field
                val path = ArrayList<Target>(4)
                for (depth in 0 until scene.nodes.size) {
                    path.add(Target(node))
                    if (!node.inert) hit.include(node)
                    if (node.id == canvas.renderRootOverride || node.isDialogRoot) break
                    node = scene.nodes[node.parentId] ?: break
                }
                if (hit.scrollId != 0 || (LAYOUT_PANS && hit.hasPan)) {
                    contact = Contact(edit, scene, canvas, path, hit, event)
                }
            }
            false
        }
    }

    override fun onDetachedFromWindow() {
        contact = null
        super.onDetachedFromWindow()
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        if (action == MotionEvent.ACTION_DOWN) contact = null
        val c = contact ?: return super.dispatchTouchEvent(event)
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) contact = null
        val canvas = c.canvas
        if (!c.scrolling) {
            if (action != MotionEvent.ACTION_MOVE || event.pointerCount != 1 || c.edit.parent !== this ||
                event.eventTime - c.down.eventTime >= ViewConfiguration.getLongPressTimeout()
            ) {
                contact = null
                return super.dispatchTouchEvent(event)
            }
            val dx = abs(event.rawX - c.down.rawX)
            val dy = event.rawY - c.down.rawY
            if (!ExactCanvasView.exceededTouchSlop(dx, dy, canvas.touchSlop.toFloat())) return super.dispatchTouchEvent(event)
            // A vertical pan can claim a diagonal before a list crosses axis slop.
            val horizontal = horizontalDrag(dx, dy)
            val pan = LAYOUT_PANS && !horizontal && c.hit.choosePan(c.scene, c.root, dx, dy) != null
            if (!pan && maxOf(dx, abs(dy)) <= canvas.touchSlop) return super.dispatchTouchEvent(event)
            if (horizontal || !c.canHandOff(dx, dy, pan)) {
                contact = null
                return super.dispatchTouchEvent(event)
            }
            val cancel = MotionEvent.obtain(event)
            try {
                cancel.action = MotionEvent.ACTION_CANCEL
                super.dispatchTouchEvent(cancel)
            } finally {
                cancel.recycle()
            }
            if (contact !== c) return true
            c.scrolling = true
            canvas.handleTouch(c.down, c.hit)
        }
        val mapped = MotionEvent.obtain(event)
        try {
            mapped.offsetLocation(-canvas.left.toFloat(), -canvas.top.toFloat())
            return canvas.onTouchEvent(mapped)
        } finally {
            mapped.recycle()
        }
    }
}

internal fun GrowingEditText.fieldInsets(style: FieldStyle?, density: Float, multiline: Boolean, heightPx: Int) {
    val horizontal = if (multiline) 0f else 10f
    val leftDp = style?.left ?: horizontal
    val topDp = style?.top ?: 0f
    val left = (leftDp * density).roundToInt()
    val top = (topDp * density).roundToInt()
    // Round each pair once so two half-pixel edges cannot take a pixel from the text.
    val right = ((leftDp + (style?.right ?: horizontal)) * density).roundToInt() - left
    val bottom = ((topDp + (style?.bottom ?: 0f)) * density).roundToInt() - top
    if (paddingLeft != left || paddingTop != top || paddingRight != right || paddingBottom != bottom) {
        setPadding(left, top, right, bottom)
    }
    if (!multiline || !isLayoutRequested) return
    val limit = textareaLineLimit(this, heightPx - top - bottom)
    if (maxLines != limit) maxLines = limit
}
