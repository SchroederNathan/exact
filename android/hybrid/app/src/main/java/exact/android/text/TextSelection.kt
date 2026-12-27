package exact.android

import android.content.ClipData
import android.content.ClipboardManager
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.os.Build
import android.os.Bundle
import android.text.Layout
import android.view.ActionMode
import android.view.HapticFeedbackConstants
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.widget.Magnifier
import android.widget.TextView
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import java.text.BreakIterator
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val TEXT_SELECTION = true

internal val SceneNode.isSelectable get() = kind == KIND_TEXT && flags and FLAG_SELECTABLE != 0

/** A session shows one selection. */
open class SelectionOwner : SliderOwner() {
    internal var selection: TextSelection? = null
    internal var held: TextSelection? = null
    internal var spoken: SpokenCaret? = null
}

/** What a selection of [node] can hold: its text, or the text of its runs. */
internal fun SceneState.selectableText(node: SceneNode): String =
    if (INLINE_PARAGRAPHS) paragraphText(node, accessible = false) else node.text

/** The lines of a text as the canvas shows them, in pixels. */
internal interface ShownLines {
    /** The gap between two characters that is nearest to a point. */
    fun gap(x: Float, y: Float): Int

    /** The character at a point, or -1 beside the line. */
    fun character(x: Float, y: Float): Int

    /** Put the edge of the selection at [gap] into [out]. True if the character inside it reads from the right. */
    fun caret(gap: Int, leading: Boolean, out: RectF): Boolean

    fun highlight(start: Int, end: Int, out: Path)
}

private class PlatformLines(private val layout: Layout) : ShownLines {
    override fun gap(x: Float, y: Float) = layout.getOffsetForHorizontal(layout.getLineForVertical(y.roundToInt()), x)

    override fun character(x: Float, y: Float): Int {
        val line = layout.getLineForVertical(y.roundToInt())
        if (x < layout.getLineLeft(line) || x > layout.getLineRight(line)) return -1
        val at = gap(x, y)
        // The nearest gap can lie behind the character under the finger.
        val before = at > layout.getLineStart(line) &&
            (at >= layout.getLineVisibleEnd(line) || x < layout.getPrimaryHorizontal(at) != layout.isRtlCharAt(at - 1))
        return if (before) at - 1 else at
    }

    /** At a soft wrap, the end belongs to the line before it. */
    override fun caret(gap: Int, leading: Boolean, out: RectF): Boolean {
        val character = if (leading) gap else gap - 1
        val line = layout.getLineForOffset(character)
        val rtl = layout.isRtlCharAt(character)
        val lineRtl = layout.getParagraphDirection(line) < 0
        val x = when {
            line != layout.getLineForOffset(gap) -> if (lineRtl) layout.getLineLeft(line) else layout.getLineRight(line)
            rtl != lineRtl -> layout.getSecondaryHorizontal(gap)
            else -> layout.getPrimaryHorizontal(gap)
        }
        out.set(x, layout.getLineTop(line).toFloat(), x, layout.getLineBottom(line).toFloat())
        return rtl
    }

    override fun highlight(start: Int, end: Int, out: Path) = layout.getSelectionPath(start, end, out)
}

/** A range of UTF-16 offsets in one text. Neither end splits a character or an atom, or crosses the other. */
internal class SelectedText private constructor(
    var text: String, var start: Int, var end: Int, private val atom: ((Int) -> IntRange?)?,
) {
    private val characters = BreakIterator.getCharacterInstance().also { it.setText(text) }
    private val wordStart: Int
    private var wordEnd: Int

    init {
        start = edge(start, back = true)
        end = edge(end, back = false)
        wordStart = start
        wordEnd = end
    }

    private fun edge(offset: Int, back: Boolean): Int {
        if (INLINE_ATOMS) atom?.invoke(offset)?.let { return if (back) it.first else it.last }
        return character(offset, back)
    }

    private fun character(offset: Int, back: Boolean): Int = when {
        characters.isBoundary(offset) -> offset
        back -> characters.preceding(offset)
        else -> characters.following(offset)
    }

    fun move(first: Boolean, offset: Int) {
        val next = edge(offset, first)
        if (first) start = minOf(next, edge(end - 1, back = true)) else end = maxOf(next, edge(start + 1, back = false))
    }

    /** Add what lies between the pressed word and [offset]. */
    fun extend(offset: Int) {
        start = minOf(wordStart, edge(offset, back = true))
        end = maxOf(wordEnd, edge(offset, back = false))
    }

    fun all() {
        start = 0
        end = text.length
    }

    /** Stay on the same characters while the text changes behind them. */
    fun follow(next: String): Boolean {
        if (next == text) {
            if (INLINE_ATOMS) snap()
            return true
        }
        if (!next.regionMatches(0, text, 0, end)) return false
        text = next
        characters.setText(next)
        end = edge(end, back = false)
        wordEnd = edge(wordEnd, back = false)
        return true
    }

    /** Another face can turn selected text into an atom. */
    private fun snap() {
        start = edge(start, back = true)
        end = edge(end, back = false)
    }

    override fun toString() = text.substring(start, end)

    companion object {
        fun between(text: String, start: Int, end: Int, atom: ((Int) -> IntRange?)?) = SelectedText(text, start, end, atom)

        fun word(text: String, offset: Int, atom: ((Int) -> IntRange?)? = null): SelectedText? {
            if (offset !in text.indices) return null
            val words = BreakIterator.getWordInstance().also { it.setText(text) }
            val end = words.following(offset)
            val start = words.previous()
            return if (text.substring(start, end).isBlank()) null else SelectedText(text, start, end, atom)
        }
    }
}

/** One of the platform's two handles, with the line edge that it hangs from. */
private class SelectionHandle {
    val caret = RectF()
    private var image: Drawable? = null
    private var left: Boolean? = null

    fun place(style: TextView, leading: Boolean) {
        if (left != leading) image = if (leading) style.textSelectHandleLeft else style.textSelectHandleRight
        left = leading
        val image = image ?: return
        // The point of the platform's handle lies a quarter of its width from one side.
        val x = (caret.left - image.intrinsicWidth * if (leading) 0.75f else 0.25f).roundToInt()
        val y = caret.bottom.roundToInt()
        image.setBounds(x, y, x + image.intrinsicWidth, y + image.intrinsicHeight)
    }

    fun holds(x: Float, y: Float, slop: Int): Boolean {
        val box = image?.bounds ?: return false
        return x >= box.left - slop && x <= box.right + slop && y >= box.top - slop && y <= box.bottom + slop
    }

    fun draw(canvas: Canvas) = image?.draw(canvas)

    val height get() = image?.intrinsicHeight ?: 0
}

/** A long press that waits for its time, and then the selection that it made. */
internal class TextSelection(
    private val scene: SceneState, private val canvas: ExactCanvasView, private val node: SceneNode, down: MotionEvent?,
) : ActionMode.Callback2(), Runnable {
    private val density = canvas.density
    private val generation = node.generation
    private val token = node.inputIdentity()
    private val downX = down?.x ?: 0f
    private val downY = down?.y ?: 0f
    private val place = FieldPlacement()
    private val toView = Matrix()
    private val toText = Matrix()
    private val clip = RectF()
    private val path = Path()
    private val bounds = RectF()
    private val shownAt = Rect()
    private val menuAt = Rect()
    private val point = FloatArray(2)
    private val atom: ((Int) -> IntRange?)? = if (INLINE_ATOMS) node::atomAround else null
    private val style by lazy { TextView(canvas.context) }
    private val ink by lazy { Paint().also { it.color = style.highlightColor } }
    private val first = SelectionHandle()
    private val last = SelectionHandle()
    var range: SelectedText? = null
        private set
    private var menu: ActionMode? = null
    private var glass: Magnifier? = null
    private var back: OnBackInvokedCallback? = null

    /** The handle in the finger, or neither while a long press extends its word. */
    private var handle: SelectionHandle? = null
    private var finger = down?.getPointerId(0) ?: 0
    private var byX = 0f
    private var byY = 0f
    var dragging = false
        private set
    private var pressed = false
    private var tapX = Float.NaN
    private var tapY = 0f

    fun on(view: View) = view === canvas

    fun shows(node: SceneNode) = node === this.node && live()

    fun live() = canvas.isAttachedToWindow && scene.nodes[node.id] === node && node.inputToken === token &&
        node.isSelectable && isCanvasTargetLive(scene, node.id, generation, canvas.renderRootOverride) &&
        range?.follow(scene.selectableText(node)) != false

    /** The lines on the screen and where they are, or null while the text is not drawn. */
    private fun lines(): ShownLines? {
        if (!live()) return null
        var turned = false
        val on = place.resolve(scene, node, canvas.renderRootOverride, density) { id ->
            canvas.gestureTransform(id).also {
                if (it != null && (it.rotateDeg != 0f || it.scale < 0f || it.scaleY < 0f)) turned = true
            }
        }
        if (!on || turned) return null
        val edges = node.fieldHints
        val shaped = scene.shapedLines(node, density)
        // Shaped glyphs stand in the box of the text, and the platform's lines inside its padding.
        var left = if (shaped != null) 0f else (edges?.left ?: 0f) * density
        var top = if (shaped != null) 0f else (edges?.top ?: 0f) * density
        val lines = shaped ?: platformLines { x, y -> left += x; top += y }
        toView.setScale(place.scale, place.scaleY)
        toView.preTranslate(left, top)
        toView.postTranslate(place.x * density, place.y * density)
        clip.set(place.left, place.top, place.right, place.bottom)
        clip.set(
            (clip.left * place.scale + place.x) * density, (clip.top * place.scaleY + place.y) * density,
            (clip.right * place.scale + place.x) * density, (clip.bottom * place.scaleY + place.y) * density,
        )
        return lines.takeIf { toView.invert(toText) }
    }

    private inline fun platformLines(at: (Float, Float) -> Unit): ShownLines {
        val edges = node.fieldHints
        val width = (node.width - (edges?.left ?: 0f) - (edges?.right ?: 0f)).coerceAtLeast(0f) * density
        if (INLINE_PARAGRAPHS && node.children.isNotEmpty()) {
            canvas.primitives.drawParagraph(null, scene, node, width, canvas.ink())
            return PlatformLines(checkNotNull(node.cachedLayout))
        }
        if (INLINE_ATOMS) canvas.layAtoms(node, width)
        return PlatformLines(canvas.primitives.linesOf(node, canvas.ink(), at))
    }

    private fun ShownLines.gapAt(x: Float, y: Float): Int {
        point[0] = x
        point[1] = y
        toText.mapPoints(point)
        return gap(point[0], point[1])
    }

    fun startWaiting() = canvas.postDelayed(this, ViewConfiguration.getLongPressTimeout().toLong())

    fun stopWaiting() = canvas.removeCallbacks(this)

    /** Select the word under the finger. */
    override fun run() {
        scene.held = null
        val lines = lines() ?: return
        val gap = lines.gapAt(downX, downY)
        val under = lines.character(point[0], point[1])
        if (under < 0) return
        val text = scene.selectableText(node)
        // A press between two words takes the nearer one.
        val word = SelectedText.word(text, under, atom)
            ?: SelectedText.word(text, if (under < gap) gap else gap - 1, atom) ?: return
        select(word)
        dragging = true
        pressed = true
        canvas.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    }

    /** Show [word] in place of any other selection of the session. */
    fun select(word: SelectedText) {
        if (scene.selection !== this) scene.selection?.clear()
        scene.selection = this
        range = word
        changed()
    }

    /** Draw the new range and tell a screen reader about it. */
    private fun changed() {
        scene.tellSelection(canvas, node, range)
        redraw()
    }

    /** Draw the highlight under glyphs that Exact has [shaped], or under the platform's lines. */
    fun highlight(target: Canvas, node: SceneNode, shaped: Boolean) {
        val range = range?.takeIf { shows(node) } ?: return
        var left = 0f
        var top = 0f
        val lines = if (shaped) scene.shapedLines(node, density) ?: return else platformLines { x, y -> left = x; top = y }
        lines.highlight(range.start, range.end, path)
        path.offset(left, top)
        target.drawPath(path, ink)
    }

    /** Draw the handles over the page and keep the menu beside the selection. */
    fun drawHandles(target: Canvas) {
        val range = range ?: return
        val lines = lines()
        bounds.setEmpty()
        if (lines != null) {
            lines.highlight(range.start, range.end, path)
            path.computeBounds(bounds, true)
            toView.mapRect(bounds)
            if (!bounds.intersect(clip)) bounds.setEmpty()
            for (at in arrayOf(first, last)) {
                val leading = at === first
                val rtl = lines.caret(if (leading) range.start else range.end, leading, at.caret)
                toView.mapRect(at.caret)
                at.place(style, leading != rtl)
                if (shown(at)) at.draw(target)
            }
        }
        // The platform hides the menu while its place is outside the view.
        if (bounds.isEmpty) shownAt.set(0, -2, 1, -1) else {
            bounds.roundOut(shownAt)
            // Below the text, the menu leaves the handles free.
            shownAt.bottom += last.height
        }
        if (shownAt == menuAt) return
        menuAt.set(shownAt)
        menu?.invalidateContentRect()
    }

    private fun shown(handle: SelectionHandle) = !bounds.isEmpty && handle.caret.left in clip.left - 1..clip.right + 1 &&
        handle.caret.bottom in clip.top - 1..clip.bottom + 1

    fun holds(x: Float, y: Float) = handleAt(x, y) != null

    private fun handleAt(x: Float, y: Float): SelectionHandle? =
        listOf(first, last).filter { shown(it) && it.holds(x, y, canvas.touchSlop) }.minByOrNull { abs(x - it.caret.left) }

    fun grab(event: MotionEvent): Boolean {
        tapX = event.x
        tapY = event.y
        val handle = handleAt(event.x, event.y) ?: return false
        this.handle = handle
        finger = event.getPointerId(0)
        byX = handle.caret.left - event.x
        byY = handle.caret.centerY() - event.y
        dragging = true
        canvas.parent?.requestDisallowInterceptTouchEvent(true)
        menu?.hide(ActionMode.DEFAULT_HIDE_DURATION.toLong())
        return true
    }

    fun drag(event: MotionEvent) {
        if (pressed) canvas.yieldTouch(event)
        pressed = false
        val action = event.actionMasked
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) return lift()
        val index = event.findPointerIndex(finger)
        val range = range ?: return
        if (action != MotionEvent.ACTION_MOVE || index < 0 || handle == null && glass == null && !moved(event)) return
        val x = event.getX(index) + byX
        val y = event.getY(index) + byY
        val at = (lines() ?: return).gapAt(x, y)
        val (start, end) = range.start to range.end
        if (handle == null) range.extend(at) else range.move(handle === first, at)
        val glass = glass ?: Magnifier.Builder(canvas).build().also { glass = it }
        glass.show(x, y)
        if (range.start != start || range.end != end) changed()
    }

    private fun lift() {
        dragging = false
        handle = null
        glass?.dismiss()
        glass = null
        open()
        redraw()
    }

    fun open() {
        if (menu != null) menu?.hide(0) else menu = canvas.startActionMode(this, ActionMode.TYPE_FLOATING)
        endOnBack()
    }

    /** Back ends the selection before it leaves the page. */
    fun endOnBack() {
        if (Build.VERSION.SDK_INT < 33 || back != null) return
        val back = OnBackInvokedCallback(::clear)
        canvas.findOnBackInvokedDispatcher()?.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_OVERLAY, back)
        this.back = back
    }

    private fun far(event: MotionEvent, x: Float, y: Float) =
        ExactCanvasView.exceededTouchSlop(event.x - x, event.y - y, canvas.touchSlop.toFloat())

    /** Whether the finger has moved too far to be a press. */
    fun moved(event: MotionEvent) = far(event, downX, downY)

    /** A press beside the handles ends the selection. */
    fun tapped(event: MotionEvent): Boolean {
        if (far(event, tapX, tapY)) tapX = Float.NaN
        return event.actionMasked == MotionEvent.ACTION_UP && !tapX.isNaN()
    }

    private fun redraw() {
        scene.markEnclosingRowDirty(node.id)
        canvas.invalidate()
    }

    fun clear() {
        if (scene.selection === this) scene.selection = null
        dragging = false
        glass?.dismiss()
        val shown = menu
        menu = null
        shown?.finish()
        if (Build.VERSION.SDK_INT >= 33) back?.let { canvas.findOnBackInvokedDispatcher()?.unregisterOnBackInvokedCallback(it) }
        back = null
        scene.tellSelection(canvas, node, null)
        redraw()
    }

    override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
        menu.add(0, android.R.id.copy, 0, android.R.string.copy).setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
        menu.add(0, android.R.id.selectAll, 1, android.R.string.selectAll).setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
        return true
    }

    override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
        val rest = range?.let { it.start > 0 || it.end < it.text.length } == true
        val item = menu.findItem(android.R.id.selectAll)
        if (item.isVisible == rest) return false
        item.isVisible = rest
        return true
    }

    override fun onGetContentRect(mode: ActionMode, view: View, rect: Rect) = rect.set(menuAt)

    override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
        val range = range?.takeIf { live() } ?: return false
        if (item.itemId == android.R.id.selectAll) {
            range.all()
            mode.invalidate()
            changed()
        } else copy(range)
        return true
    }

    fun copy(range: SelectedText) {
        val text = if (INLINE_ATOMS && node.children.isEmpty()) node.atomSource(range.start, range.end) else "$range"
        canvas.context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, text))
        clear()
    }

    override fun onDestroyActionMode(mode: ActionMode) {
        if (mode === menu) {
            menu = null
            clear()
        }
    }
}

/** Whether a long press here selects. A link or a pill in the text still takes a tap, and a button around it takes both. */
internal fun CanvasHitResult.selectsText(scene: SceneState): Boolean = textId != 0 && gestures.isEmpty() &&
    (pressableId == 0 || generateSequence(scene.nodes[pressableId]) { scene.nodes[it.parentId] }.any { it.id == textId })

/** Remember a press on a selectable text. It selects a word unless the finger moves or lifts first. */
internal fun SceneState.holdText(canvas: ExactCanvasView, hit: CanvasHitResult, event: MotionEvent) {
    val node = nodes[hit.textId]?.takeIf { hit.selectsText(this) && selectableText(it).isNotBlank() } ?: return
    held = TextSelection(this, canvas, node, event).also(TextSelection::startWaiting)
}

/** Offer a touch to the handles, or to the long press that waits. False leaves it to the canvas. */
internal fun SceneState.touchSelection(canvas: ExactCanvasView, event: MotionEvent): Boolean {
    val action = event.actionMasked
    held?.let { if (action != MotionEvent.ACTION_MOVE || it.moved(event)) dropHeld() }
    val shown = selection?.takeIf { it.on(canvas) } ?: return false
    if (action == MotionEvent.ACTION_DOWN) return shown.grab(event)
    if (shown.dragging) {
        shown.drag(event)
        return true
    }
    if (shown.tapped(event)) shown.clear()
    return false
}

/** Whether a field takes a press, which ends the selection. A handle can hang over the field. */
internal fun SceneState.leaveSelection(canvas: ExactCanvasView, x: Float, y: Float): Boolean {
    if (selection?.let { it.on(canvas) && it.holds(x, y) } == true) return false
    endSelection(canvas)
    return true
}

internal fun SceneState.drawHighlight(canvas: ExactCanvasView, target: Canvas, node: SceneNode, shaped: Boolean) {
    selection?.let { if (it.on(canvas)) it.highlight(target, node, shaped) }
}

internal fun SceneState.drawHandles(canvas: ExactCanvasView, target: Canvas) {
    selection?.let { if (it.on(canvas)) it.drawHandles(target) }
}

private fun SceneState.dropHeld() {
    held?.stopWaiting()
    held = null
}

internal fun SceneState.keepSelection(canvas: ExactCanvasView) {
    selection?.let { if (it.on(canvas) && !it.live()) it.clear() }
}

internal fun SceneState.endSelection(canvas: ExactCanvasView): Boolean {
    if (held?.on(canvas) == true) dropHeld()
    val shown = selection?.takeIf { it.on(canvas) } ?: return false
    shown.clear()
    return true
}

private const val SPOKEN_STEPS =
    AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER or AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD

/** Where a screen reader stands in a text. It moves [to], and what lies between it and [from] is selected. */
internal class SpokenCaret(private val node: SceneNode, val from: Int, val to: Int) {
    private val token = node.inputIdentity()

    /** The scene uses a node again for another text. */
    fun isIn(node: SceneNode) = node === this.node && node.inputToken === token
}

/** The selection or the caret of a text. A selection that a finger has changed is read forwards. */
private fun SceneState.spokenCaret(node: SceneNode, text: String): SpokenCaret? {
    val last = spoken?.takeIf { it.isIn(node) }
    val range = selection?.takeIf { it.shows(node) }?.range
        ?: return last?.takeIf { it.from == it.to && it.to <= text.length }
    return last?.takeIf { minOf(it.from, it.to) == range.start && maxOf(it.from, it.to) == range.end }
        ?: SpokenCaret(node, range.start, range.end)
}

/** Offer the actions of the platform's own selectable text. */
internal fun SceneState.describeSelection(info: AccessibilityNodeInfo, node: SceneNode) {
    val text = selectableText(node)
    // The offsets would differ where a run is hidden from the screen reader.
    if (text.isEmpty() || text != info.text) return
    val at = spokenCaret(node, text)
    info.setTextSelection(at?.from ?: -1, at?.to ?: -1)
    if (Build.VERSION.SDK_INT >= 33) info.isTextSelectable = true
    info.movementGranularities = SPOKEN_STEPS
    info.addAction(AccessibilityAction.ACTION_SET_SELECTION)
    info.addAction(AccessibilityAction.ACTION_NEXT_AT_MOVEMENT_GRANULARITY)
    info.addAction(AccessibilityAction.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY)
    if (at != null && at.from != at.to) info.addAction(AccessibilityAction.ACTION_COPY)
}

internal fun SceneState.selectByAction(canvas: ExactCanvasView, node: SceneNode, action: Int, arguments: Bundle?): Boolean {
    val text = selectableText(node)
    if (INLINE_PARAGRAPHS && text != paragraphText(node, accessible = true)) return false
    when (action) {
        AccessibilityNodeInfo.ACTION_COPY -> {
            val shown = selection?.takeIf { it.shows(node) } ?: return false
            shown.copy(shown.range ?: return false)
        }
        AccessibilityNodeInfo.ACTION_SET_SELECTION -> {
            val from = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, -1) ?: -1
            val to = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, -1) ?: -1
            if (from == -1 && to == -1) {
                spoken = null
                selection?.takeIf { it.shows(node) }?.clear()
                return true
            }
            if (from < 0 || from > to || to > text.length) return false
            speakFrom(canvas, node, text, from, to)
            if (from != to) selection?.open()
        }
        AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY -> return step(canvas, node, text, true, arguments ?: return false)
        AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY -> return step(canvas, node, text, false, arguments ?: return false)
        else -> return false
    }
    return true
}

private fun SceneState.speakFrom(canvas: ExactCanvasView, node: SceneNode, text: String, from: Int, to: Int) {
    val shown = selection?.takeIf { it.shows(node) }
    if (from == to) {
        spoken = SpokenCaret(node, from, to)
        if (shown != null) shown.clear() else tellSelection(canvas, node, null)
        return
    }
    val range = SelectedText.between(text, minOf(from, to), maxOf(from, to), if (INLINE_ATOMS) node::atomAround else null)
    spoken = if (from < to) SpokenCaret(node, range.start, range.end) else SpokenCaret(node, range.end, range.start)
    (shown ?: TextSelection(this, canvas, node, null)).run {
        select(range)
        endOnBack()
    }
}

/** Move by a character or a word, as the platform's views do, and tell the screen reader what to read. */
private fun SceneState.step(canvas: ExactCanvasView, node: SceneNode, text: String, forward: Boolean, arguments: Bundle): Boolean {
    val by = arguments.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, 0)
    if (by == 0 || by and SPOKEN_STEPS != by) return false
    val now = spokenCaret(node, text)
    var (start, end) = segment(text, now?.to ?: if (forward) 0 else text.length, forward, by == AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD)
        ?: return false
    if (INLINE_ATOMS) {
        node.atomAround(start)?.let { start = it.first }
        node.atomAround(end)?.let { end = it.last }
    }
    val to = if (forward) end else start
    val extends = arguments.getBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN, false)
    speakFrom(canvas, node, text, if (extends) now?.from ?: if (forward) start else end else to, to)
    canvas.ax.sendVirtual(node.id, AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY) {
        it.text.add(text)
        it.fromIndex = start
        it.toIndex = end
        it.movementGranularity = by
        it.action = if (forward) AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
            else AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
    }
    return true
}

/** The next character or word from [at], or null at the end of the text. */
private fun segment(text: String, at: Int, forward: Boolean, words: Boolean): Pair<Int, Int>? {
    val breaks = (if (words) BreakIterator.getWordInstance() else BreakIterator.getCharacterInstance()).also { it.setText(text) }
    var near = at
    // Spaces and signs are no words.
    if (forward) {
        while (words && near < text.length && !Character.isLetterOrDigit(text.codePointAt(near))) near = breaks.following(near)
        return if (near >= text.length) null else near to breaks.following(near)
    }
    while (words && near > 0 && !Character.isLetterOrDigit(text.codePointBefore(near))) near = breaks.preceding(near)
    return if (near <= 0) null else breaks.preceding(near) to near
}

/** Tell a screen reader where the selection or its caret is now. */
internal fun SceneState.tellSelection(canvas: ExactCanvasView, node: SceneNode, range: SelectedText?) {
    canvas.ax.sendVirtual(node.id, AccessibilityEvent.TYPE_VIEW_TEXT_SELECTION_CHANGED) {
        val text = selectableText(node)
        val at = spokenCaret(node, text)
        it.text.add(text)
        it.itemCount = text.length
        it.fromIndex = range?.start ?: at?.from ?: -1
        it.toIndex = range?.end ?: at?.to ?: -1
    }
}
