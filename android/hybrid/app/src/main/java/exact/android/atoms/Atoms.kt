package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.text.style.ReplacementSpan
import android.text.style.StrikethroughSpan
import android.view.KeyEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64
import kotlin.math.ceil
import org.json.JSONArray

internal const val INLINE_ATOMS = true
internal const val ATOM_PRESS = 62

private const val TAIL_MAGIC = 0x4D4F5441

/** The first of the pills' actions, after the numbers of [CanvasAccessibility]. */
private const val AX_ATOM = 0x02040000

/** What a pill is in the laid out text. It takes no part in its direction and a line can break beside it. */
private const val PLACE = '￼'

/** The room beside a pill's label, in dp. An icon of -1 is as tall as the font's capitals. */
internal class AtomRoom(val inset: Float, val icon: Float, val gap: Float, val label: String) {
    companion object {
        /** Reads "inset icon gap label". */
        fun read(text: String): AtomRoom? {
            val parts = text.split(' ', limit = 4)
            // An endless length would not fit the pixels of a picture.
            val room = parts.take(3).mapNotNull { it.toFloatOrNull()?.coerceAtMost(10_000f) }
            return if (parts.size == 4 && room.size == 3) AtomRoom(room[0], room[1], room[2], parts[3]) else null
        }
    }
}

/** A pill of a Markdown text: the place of its label in the text, its paint and its source (LLP 1045.000). */
internal class Atom(row: JSONArray, dark: Boolean, val fontSize: Float) {
    val start = row.getInt(0)
    val end = start + row.getInt(1)
    val room = checkNotNull(AtomRoom.read(row.getString(2)))
    val isSymbol = row.getInt(3) == 2
    /** Empty for an icon without a size, which nothing loads or draws. */
    val picture: String = if (room.icon == 0f) "" else row.getString(4)
    val source: String = row.getString(5)
    val border = row.getDouble(6).toFloat()
    val radius = row.getDouble(7).toFloat()
    val ink = colour(row, 8, dark)
    val fill = colour(row, 9, dark) ?: if (dark) 0x3D767680 else 0x1F767680
    val edge = colour(row, 10, dark)
    val underline = row.getInt(11) != 0
    val direction = row.getInt(12)
    val name: String = row.getString(13)

    /** For a pill that hears a press, the place of its source in the Markdown. */
    private val place = row.optJSONArray(14)?.let { it.getInt(1) to it.getInt(2) }
    val pressable get() = place != null

    /** The size to ask of a picture. It needs no measured font, so that every caller asks for the same. */
    fun pixels(density: Float) = ceil((if (room.icon < 0f) fontSize else room.icon) * density).toInt()

    fun event(metaState: Int): String {
        val (from, to) = checkNotNull(place)
        val keys = intArrayOf(KeyEvent.META_SHIFT_ON, KeyEvent.META_CTRL_ON, KeyEvent.META_ALT_ON, KeyEvent.META_META_ON)
            .withIndex().sumOf { (bit, key) -> if (metaState and key != 0) 1 shl bit else 0 }
        return "$from $to $keys\n$source"
    }

    /** A pair of 0xRRGGBBAA colours, for the light and the dark scheme. */
    private fun colour(row: JSONArray, at: Int, dark: Boolean): Int? = row.optJSONArray(at)?.let {
        Integer.rotateRight(it.getLong(if (dark) 1 else 0).toInt(), 8)
    }
}

internal class TextRun(buf: ByteBuffer) {
    val length = buf.int
    val size = buf.float
    val weight = buf.int
    val family = buf.int
    val italic = buf.int != 0
    val numeric = buf.int
    val decoration = buf.int

    fun paint(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint = measurer.drawPaintFor(
        SceneNode(0).also {
            it.fontSize = size
            it.fontWeight = weight
            it.fontFamily = family
            it.letterSpacing = node.letterSpacing
            it.textFlags = (numeric and 1) or (if (italic) 2 else 0) or (decoration and 3 shl 2)
            if (TEXT_LANGUAGE) it.language = node.language
        },
        ink,
    )
}

/** The styled runs of a Markdown text, and its pills in their order. */
internal class AtomText(wire: String, dark: Boolean) {
    private val runs: List<TextRun>
    val pills: List<Atom>

    init {
        val bytes = ByteBuffer.wrap(Base64.getDecoder().decode(wire.substringBefore('\n'))).order(ByteOrder.LITTLE_ENDIAN)
        runs = buildList { while (bytes.hasRemaining()) add(TextRun(bytes)) }
        val sizes = HashMap<Int, Float>()
        runs.fold(0) { start, run ->
            sizes[start] = run.size
            start + run.length
        }
        val rows = wire.substringAfter('\n', "[]").let(::JSONArray)
        pills = List(rows.length()) { at ->
            val row = rows.getJSONArray(at)
            Atom(row, dark, sizes[row.getInt(0)] ?: 0f)
        }
    }

    /** The only style of a text without pills, which needs no spans. */
    fun paint(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint? =
        runs.singleOrNull()?.takeIf { pills.isEmpty() }?.paint(node, measurer, ink)

    fun styled(text: String, paintOf: (TextRun) -> LabelPaint, pillOf: (LabelPaint, Atom, String) -> AtomSpan): CharSequence {
        val styled = SpannableStringBuilder()
        val pills = pills.associateBy { it.start }
        for (run in runs) {
            val start = styled.length
            val piece = text.substring(start, minOf(start + run.length, text.length))
            val style = paintOf(run)
            val pill = pills[start]
            if (pill != null) styled.appendPill(piece.length, pillOf(style, pill, piece)) else styled.appendRun(piece, style)
            if (!TEXT_DECORATION && pill == null && run.decoration and 2 != 0) {
                styled.setSpan(StrikethroughSpan(), start, styled.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        }
        return styled
    }
}

private fun SpannableStringBuilder.appendRun(piece: String, style: LabelPaint) {
    if (piece.isNotEmpty()) append(piece, InlineStyle(style), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

private fun SpannableStringBuilder.appendPill(length: Int, span: AtomSpan) {
    append(PLACE.toString().repeat(length), span, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

/** Append a run that the engine measures. A pill's run is its place, its room and its label. */
internal fun SpannableStringBuilder.appendMeasured(piece: String, style: LabelPaint, limit: Int, density: Float) {
    val room = if (piece.startsWith(PLACE)) AtomRoom.read(piece.substring(1)) else null
    if (room == null) return appendRun(piece, style)
    appendPill(room.label.length, AtomSpan(style, room, room.label, limit, density))
}

/** The images and symbols that an icon is drawn from. */
internal class AtomIcons(val images: ImageStore, val symbols: ExactSymbolRenderer)

/** An icon and a label that take one place in a line, no wider than the line of [limit] pixels. */
internal class AtomSpan(
    private val style: LabelPaint, private val room: AtomRoom, private val label: String, limit: Int,
    val density: Float, val atom: Atom? = null, private val icons: AtomIcons? = null,
) : ReplacementSpan() {
    private val capitals = Rect().also { style.getTextBounds("H", 0, 1, it) }.height().toFloat()
    private val side = if (room.icon < 0f) capitals else room.icon * density
    private val width = ceil(style.measureText(label) + (2 * room.inset + room.gap) * density + side).toInt()
        .coerceAtMost(limit).coerceAtLeast(1)

    /** Whether the pill reads from the right. */
    var rtl = false

    /** Where the pill was last drawn in its layout, in pixels. */
    val box = RectF()

    // The font's own line, which leaves the height of the line as it is without the pill.
    override fun getSize(paint: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        if (fm != null) style.getFontMetricsInt(fm)
        return width
    }

    override fun draw(
        canvas: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint,
    ) {
        val atom = atom ?: return
        box.set(x, y + style.ascent() + density, x + width, y + style.descent())
        val ink = atom.ink ?: style.color
        val corner = if (atom.radius < 0f) style.textSize * 0.3f else atom.radius * density
        val radius = corner.coerceIn(0f, minOf(box.width(), box.height()) / 2)
        val brush = Paint(Paint.ANTI_ALIAS_FLAG)
        brush.color = atom.fill
        canvas.drawRoundRect(box, radius, radius, brush)
        val border = atom.border * density
        if (border > 0f && box.width() > border && box.height() > border) {
            brush.style = Paint.Style.STROKE
            brush.strokeWidth = border
            brush.color = atom.edge ?: ink
            val line = RectF(box).apply { inset(border / 2, border / 2) }
            val inner = (radius - border / 2).coerceAtLeast(0f)
            canvas.drawRoundRect(line, inner, inner, brush)
        }
        var left = box.left + room.inset * density
        var right = box.right - room.inset * density
        // A pill cut to its line can have less room than its icon asks for.
        val wide = minOf(side, right - left)
        if (wide > 0f) {
            // An icon as tall as the capitals stands on the baseline. None is taller than the pill.
            val tall = minOf(side, box.height())
            val above = (y - (capitals + tall) / 2).coerceIn(box.top, box.bottom - tall)
            drawIcon(canvas, atom, ink, if (rtl) right - wide else left, above, wide, tall)
            if (rtl) right -= side + room.gap * density else left += side + room.gap * density
        }
        if (right <= left) return
        val pen = TextPaint(style)
        pen.color = ink
        pen.isUnderlineText = atom.underline
        pen.isStrikeThruText = false
        // The rounded width can be a fraction of a pixel less than the label's own.
        val shown = TextUtils.ellipsize(label, pen, right - left + 1f, TextUtils.TruncateAt.END).toString()
        canvas.drawText(shown, if (rtl) right - pen.measureText(shown) else left, y.toFloat(), pen)
    }

    private fun drawIcon(canvas: Canvas, atom: Atom, ink: Int, left: Float, top: Float, wide: Float, tall: Float) {
        val icons = icons ?: return
        if (atom.isSymbol) {
            val saved = canvas.save()
            canvas.translate(left, top)
            icons.symbols.draw(canvas, atom.picture, ink, wide, tall)
            canvas.restoreToCount(saved)
        } else if (atom.picture.isNotEmpty()) {
            val pixels = atom.pixels(density)
            // The pill holds its place while the picture loads. Its arrival draws the text again.
            val picture = icons.images.getOrFetch(atom.picture, pixels, pixels, FIT_CONTAIN) ?: return
            val fit = minOf(wide / picture.width, tall / picture.height)
            val (across, high) = picture.width * fit to picture.height * fit
            val (x, y) = left + (wide - across) / 2 to top + (tall - high) / 2
            canvas.drawBitmap(picture, null, RectF(x, y, x + across, y + high), Paint(Paint.FILTER_BITMAP_FLAG))
        }
    }
}

open class AtomNode : ContextNode() {
    internal var atoms: AtomText? = null
}

internal open class AtomHit : ToggleHit() {
    /** The pill that takes the press. */
    var atom: Atom? = null
}

internal fun SceneState.readAtoms(buf: ByteBuffer) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != TAIL_MAGIC) return
    buf.int
    repeat(buf.int) { nodes[buf.int]?.let { setAtoms(it, null) } }
    repeat(buf.int) {
        val node = nodes[buf.int]
        val dark = buf.get().toInt() != 0
        val wire = readUtf8(buf)
        if (node != null) setAtoms(node, AtomText(wire, dark))
    }
}

private fun SceneState.setAtoms(node: SceneNode, atoms: AtomText?) {
    removeAtoms(node)
    node.atoms = atoms
    for (atom in atoms?.pills.orEmpty()) {
        if (!atom.isSymbol && atom.picture.isNotEmpty()) imageNodesByUrl.getOrPut(atom.picture) { HashSet() }.add(node.id)
    }
    node.cachedLayout = null
    node.singleLineState = 0
    markEnclosingRowDirty(node.id)
}

internal fun SceneState.removeAtoms(node: SceneNode) {
    for (atom in node.atoms?.pills.orEmpty()) {
        val users = imageNodesByUrl[atom.picture] ?: continue
        users.remove(node.id)
        if (users.isEmpty()) imageNodesByUrl.remove(atom.picture)
    }
    node.atoms = null
}

/** Whether a press can end on one of the pills. A press on the text around them has no target. */
internal val SceneNode.hearsAtoms get() = atoms?.pills?.any { it.pressable } == true

/** The size in pixels of an icon that this text asks for, or 0 for another node. */
internal fun SceneNode.atomPicture(url: String, density: Float): Int =
    atoms?.pills?.firstOrNull { !it.isSymbol && it.picture == url }?.pixels(density) ?: 0

/** The label that holds [offset] between its ends. */
internal fun SceneNode.atomAround(offset: Int): IntRange? =
    atoms?.pills?.firstOrNull { offset > it.start && offset < it.end }?.let { it.start..it.end }

/** The text of a range, with the Markdown source of each pill in the place of its label. */
internal fun SceneNode.atomSource(start: Int, end: Int): String = buildString {
    var at = start
    for (pill in atoms?.pills.orEmpty()) {
        if (pill.start < start || pill.end > end) continue
        append(text, at, pill.start).append(pill.source)
        at = pill.end
    }
    append(text, at, end)
}

/** The style of a text that has one run and no pills. The text's own style is not that of its run. */
internal fun SceneNode.atomPaint(measurer: TextMeasurer, ink: Int): LabelPaint? = atoms?.paint(this, measurer, ink)

/** Several runs draw where StaticLayout puts them, as they are measured. */
internal fun CanvasPrimitives.textLeading(node: SceneNode, layout: StaticLayout): Float =
    if (node.atoms != null && layout.text is Spanned) 0f else leading(node, layout.paint as LabelPaint)

/** Lay out the styled runs of a Markdown text for the drawing that follows. */
internal fun ExactCanvasView.layAtoms(node: SceneNode, width: Float) {
    val atoms = node.atoms ?: return
    val wide = ceil(width).toInt().coerceAtLeast(1)
    val ink = if (node.hasTextColor) node.textColor else ink()
    val laid = node.cachedLayout
    if (laid != null && node.cachedLayoutWidthPx == wide && (!HOVER_LOOK || laid.showsInk(ink))) return
    val measurer = primitives.measurer
    val icons = AtomIcons(images, symbols)
    val limit = if (node.cutsLine) Int.MAX_VALUE else wide
    // The one-line drawing uses the text's own style.
    node.singleLineState = 2
    val layout = primitives.obtainLayout(node, width, ink) {
        if (node.atomPaint(measurer, ink) != null) node.text
        else atoms.styled(node.layoutText(node.text), { it.paint(node, measurer, ink) }) { style, atom, label ->
            AtomSpan(style, atom.room, label, limit, density, atom, icons)
        }
    }
    val text = layout.text as? Spanned ?: return
    for (span in text.getSpans(0, text.length, AtomSpan::class.java)) {
        span.rtl = when (span.atom?.direction) {
            1 -> false
            2 -> true
            else -> layout.getParagraphDirection(layout.getLineForOffset(text.getSpanStart(span))) < 0
        }
    }
}

/** Whether the point, in dp of the text's box, is on a pill that hears a press. The pill keeps it from the text. */
internal fun CanvasHitResult.pressAtom(node: SceneNode, sx: Float, sy: Float, x: Float, y: Float): Boolean {
    if (node.atoms == null || node.isDisabled) return false
    val text = node.cachedLayout?.text as? Spanned ?: return false
    val left = node.fieldHints?.left ?: 0f
    val top = node.fieldHints?.top ?: 0f
    val span = text.getSpans(0, text.length, AtomSpan::class.java).firstOrNull {
        it.atom?.pressable == true && it.box.contains((x - left) * it.density, (y - top) * it.density)
    } ?: return false
    val scale = span.density
    val boxX = span.box.left / scale + left
    val boxY = span.box.top / scale + top
    press(node, sx + boxX, sy + boxY, x - boxX, y - boxY, span.box.height() / scale)
    pressableW = span.box.width() / scale
    pressableBoxX = boxX
    pressableBoxY = boxY
    atom = span.atom
    if (TEXT_SELECTION && node.isSelectable) textId = node.id
    hitAny = true
    include(node)
    return true
}

internal fun ExactCanvasView.pressAtom(id: Int, atom: Atom, metaState: Int) = commitGesture(id, ATOM_PRESS, atom.event(metaState))

/** Offer each pill that hears a press as an action of its text, which a screen reader lists by name. */
internal fun SceneNode.describeAtoms(info: AccessibilityNodeInfo) {
    atoms?.pills?.forEachIndexed { at, pill ->
        if (pill.pressable) info.addAction(AccessibilityAction(AX_ATOM + at, pill.name.ifEmpty { text.substring(pill.start, pill.end) }))
    }
}

internal fun SceneNode.atomNamed(action: Int): Atom? = atoms?.pills?.getOrNull(action - AX_ATOM)?.takeIf { it.pressable }
