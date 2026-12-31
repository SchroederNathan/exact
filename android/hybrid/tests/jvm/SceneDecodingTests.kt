package exact.android

import android.text.StaticLayout
import android.text.TextPaint
import java.nio.ByteBuffer
import java.nio.ByteOrder

// Decoding a scene delta: truncated tails are refused and a whole delta keeps the scroll offset.

internal fun emptyScene(): ByteBuffer {
    val buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN)
    buf.putLong(1L) // revision
    buf.putInt(1) // generation
    buf.put(1.toByte()) // whole
    // Counts for roots, removals, renewals, nodes, gestures, removed gestures, styles and reorders.
    repeat(8) { buf.putInt(0) }
    return buf
}

internal fun ByteBuffer.bytes() = array().copyOf(position())

internal fun testTruncatedEntriesTailThrowsFailClosed() {
    // Construct a delta whose ENTR tail claims count=2 entries (72 bytes) but provides only 36 bytes.
    val buf = emptyScene()
    buf.putInt(ENTRIES_TAIL_MAGIC)
    buf.putInt(2) // count = 2
    // Write only 1 entry (36 bytes), truncating entry 2.
    buf.putLong(10L) // visit
    buf.putInt(1) // nodeId
    buf.putInt(0) // outlet
    buf.putFloat(0f) // colX
    buf.putFloat(0f) // colW
    buf.putInt(0) // order
    buf.putInt(0) // modalGroup
    buf.put(0.toByte()) // column
    buf.put(0.toByte()) // presentation
    buf.put(1.toByte()) // flags
    buf.put(0.toByte()) // pad
    requireThrows("truncated ENTR tail") {
        SceneState().applyDelta(buf.bytes())
    }
    requireThrows("ENTR magic with missing count") {
        SceneState().applyDelta(emptyScene().putInt(ENTRIES_TAIL_MAGIC).bytes())
    }
}

internal fun testTruncatedExglTailThrowsWithoutMutatingTier2Host() {
    val scene = SceneState()
    val node = SceneNode(42)
    scene.nodes[42] = node
    val host = Tier2Host()

    // First apply a valid EXGL tail so host holds an entry for node 42.
    val good = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
    good.putInt(ExglWire.TAIL_MAGIC)
    good.putInt(1) // 1 face
    good.putInt(0)
    val fBytes = "sans-serif".toByteArray(Charsets.UTF_8)
    good.putInt(fBytes.size)
    good.put(fBytes)
    good.putInt(1) // 1 update
    good.putInt(42)
    val wBytes = "valid-wire".toByteArray(Charsets.UTF_8)
    good.putInt(wBytes.size)
    good.put(wBytes)
    good.putInt(0) // 0 removed
    good.flip()
    var dirtyCount = 0
    host.applyTail(good, scene) { dirtyCount++ }
    requireHybridEquals(1, dirtyCount, "valid EXGL tail marks node dirty")

    // Now feed a truncated EXGL tail (claims 1 update + 1 removal, truncated before removal id).
    val bad = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
    bad.putInt(ExglWire.TAIL_MAGIC)
    bad.putInt(0) // 0 faces
    bad.putInt(1) // 1 update
    bad.putInt(42)
    val w2 = "corrupt-overwrite".toByteArray(Charsets.UTF_8)
    bad.putInt(w2.size)
    bad.put(w2)
    bad.putInt(1) // claims 1 removed id, but 0 bytes follow!
    bad.flip()
    var badDirty = 0
    requireThrows("truncated EXGL tail") {
        host.applyTail(bad, scene) { badDirty++ }
    }
    requireHybridEquals(0, badDirty, "truncated EXGL tail must not mutate node state before failing")

    // Negative faceCount must also throw rather than returning silently.
    val neg = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
    neg.putInt(ExglWire.TAIL_MAGIC)
    neg.putInt(-1)
    neg.flip()
    requireThrows("negative EXGL face count") {
        host.applyTail(neg, scene) {}
    }
}

internal fun testTruncatedRun() {
    // The ellipsis is drawn at byte 2 but has no source bytes of its own.
    val run = ExglWire.GlyphRun(
        DEVICE_FACE, 18f.toBits(), 0, 0, intArrayOf(1, 2),
        floatArrayOf(0f, 0f, 10f, 0f), floatArrayOf(10f, 8f), intArrayOf(0, 2), intArrayOf(2, 2),
    )
    val line = ExglWire.DecodedLine(0f, 0f, 13f, 18f, 20f, listOf(run))
    val doc = ExglWire.DecodedDocument(3, listOf(line), "read", false)
    val visible = GlyphTextRenderer.selectionRects(doc, 0, 4).single()
    requireHybridEquals(10f, visible.right, "the control ends before the ellipsis")
    check(GlyphTextRenderer.selectionRects(doc, 2, 4).isEmpty())
}

/** A run is drawn by the layout that its paragraph keeps, so a new colour alone must drop it. */
internal fun testRunColourDropsTheParagraphLayout() {
    fun runDelta(revision: Long, mask: Int, colour: Int): ByteArray {
        val buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(revision)
        buf.putInt(1) // scene generation
        buf.put(0) // a part of the scene
        buf.putInt(1); buf.putInt(1) // roots = [1]
        repeat(2) { buf.putInt(0) } // removed, renewed
        buf.putInt(1); buf.putInt(2) // the run
        buf.put(mask.toByte())
        buf.putInt(colour)
        if (mask == MASK_PAINT) {
            repeat(12) { buf.putInt(0) } // border widths and colours, corner radii
        } else {
            buf.putFloat(16f)
            buf.putShort(400)
            buf.putFloat(0f)
            buf.put(0)
            buf.put(28)
            buf.putFloat(1f)
            buf.put(0)
            buf.putShort(0)
        }
        repeat(4) { buf.putInt(0) } // gestures, removed gestures, styles, reorders
        return buf.bytes()
    }

    val scene = SceneState()
    val paragraph = SceneNode(1).apply { kind = KIND_TEXT; children = intArrayOf(2) }
    val run = SceneNode(2).apply { kind = KIND_TEXT; text = "tinted"; parentId = 1 }
    scene.nodes[1] = paragraph
    scene.nodes[2] = run
    var revision = 0L
    scene.applyDelta(runDelta(++revision, MASK_TEXT_STYLE, 0xFF7C47D9.toInt()))
    for (mask in listOf(MASK_TEXT_STYLE, MASK_PAINT)) {
        paragraph.cachedLayout = StaticLayout.Builder.obtain("", 0, 0, TextPaint(), 1).build()
        scene.applyDelta(runDelta(++revision, mask, 0xFF677823.toInt()))
        check(paragraph.cachedLayout == null) { "the paragraph kept the run's last colour, mask $mask" }
    }
    requireHybridEquals(0xFF677823.toInt(), run.textColor, "ink")
    requireHybridEquals(0xFF677823.toInt(), run.bgColor, "background")
}

internal fun testTextsAreStrictUtf8() {
    fun read(bytes: ByteArray) = SceneState().decodeStrictUtf8(byteArrayOf(-1) + bytes + -1, 1, bytes.size)
    // The last one has the character that stands for malformed bytes elsewhere.
    for (text in listOf("", "Café", "日本語", "👩‍👩‍👧", "a\u0000b", "\uFFFD")) check(read(text.toByteArray()) == text) { text }
    for (bytes in listOf(byteArrayOf(-1), byteArrayOf(97, -61), byteArrayOf(-64, -128), byteArrayOf(-19, -96, -128))) {
        requireThrows("malformed ${bytes.toList()}") { read(bytes) }
    }
}

internal fun testDrawPaintsStayBounded() {
    val measurer = TextMeasurer(1f)
    val node = SceneNode(1).apply { kind = KIND_TEXT }
    for (step in 1..2000) {
        val ink = 0xFF000000.toInt() or step
        requireHybridEquals(ink, measurer.drawPaintFor(node, ink).color, "ink")
    }
    val kept = TextMeasurer::class.java.getDeclaredField("drawPaints").apply { isAccessible = true }
        .get(measurer) as Map<*, *>
    check(kept.size in 1..512) { "${kept.size} paints" }
}

internal fun testWholeDeltaPreservesScrollAcrossSameGenAndDropsOnRenewal() {
    fun singleScrollNodeDelta(
        revision: Long,
        nodeGen: Int,
        renewed: Boolean,
        textColor: Int,
        hasTextColor: Boolean,
    ): ByteArray {
        val buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(revision)
        buf.putInt(1) // scene generation
        buf.put(1.toByte()) // whole = true
        buf.putInt(1); buf.putInt(7) // roots = [7]
        buf.putInt(0) // removed
        if (renewed) { buf.putInt(1); buf.putInt(7) } else { buf.putInt(0) } // renewed
        buf.putInt(1) // 1 node
        buf.putInt(7) // id
        buf.put((MASK_GEOM or MASK_TEXT_STYLE or MASK_SCROLL).toByte())
        // MASK_GEOM
        buf.putInt(nodeGen)
        buf.put(KIND_BOX.toByte())
        buf.put(0.toByte()) // role
        buf.putInt(FLAG_SCROLLS)
        buf.putInt(0) // parent
        buf.putFloat(0f); buf.putFloat(0f); buf.putFloat(300f); buf.putFloat(600f)
        buf.put(0.toByte()) // inert
        // MASK_TEXT_STYLE
        buf.putInt(textColor)
        buf.putFloat(16f)
        buf.putShort(400.toShort())
        buf.putFloat(0f)
        buf.put(0.toByte())
        buf.put((if (hasTextColor) 28 else 12).toByte())
        buf.putFloat(1f)
        buf.put(0.toByte())
        buf.putShort(0.toShort())
        // MASK_SCROLL
        buf.putFloat(500f); buf.putFloat(1200f)
        buf.putFloat(Float.POSITIVE_INFINITY); buf.putFloat(Float.POSITIVE_INFINITY)
        // gestures, removed gestures, styles, reorders
        repeat(4) { buf.putInt(0) }
        return buf.bytes()
    }

    val scene = SceneState()
    scene.applyDelta(singleScrollNodeDelta(1L, nodeGen = 3, renewed = false, textColor = 0, hasTextColor = true))
    val first = scene.nodes[7]!!
    requireHybridTrue(first.hasTextColor) { "transparent black must preserve hasTextColor=true" }
    requireHybridEquals(3, (first.textFlags shr 2) and 3, "colour presence preserves underline and strike")
    requireHybridEquals(0, first.textColor, "transparent black ARGB")
    first.scrollX = 12f
    first.scrollY = 240f

    // Same generation, non-renewed whole refresh (e.g. live theme/palette change) preserves scroll.
    scene.applyDelta(singleScrollNodeDelta(2L, nodeGen = 3, renewed = false, textColor = 0, hasTextColor = false))
    val refreshed = scene.nodes[7]!!
    requireHybridEquals(12f, refreshed.scrollX, "whole theme refresh preserves scrollX")
    requireHybridEquals(240f, refreshed.scrollY, "whole theme refresh preserves scrollY")
    requireHybridTrue(!refreshed.hasTextColor) { "omitted colour clears hasTextColor" }

    // Renewed node ID drops saved scroll even when generation matches.
    scene.applyDelta(singleScrollNodeDelta(3L, nodeGen = 3, renewed = true, textColor = 0, hasTextColor = false))
    val renewedNode = scene.nodes[7]!!
    requireHybridEquals(0f, renewedNode.scrollX, "renewed node drops saved scrollX")
    requireHybridEquals(0f, renewedNode.scrollY, "renewed node drops saved scrollY")

    // New generation also drops saved scroll.
    renewedNode.scrollY = 180f
    scene.applyDelta(singleScrollNodeDelta(4L, nodeGen = 4, renewed = false, textColor = 0, hasTextColor = false))
    val nextGen = scene.nodes[7]!!
    requireHybridEquals(0f, nextGen.scrollY, "generation bump drops saved scrollY")
}

private fun SceneState.readingLayout(
    width: Float, whole: Boolean = false, top: Float? = null,
    columns: Int = 0, placed: Boolean = false, kind: Int = KIND_SCROLL,
    renewed: Int = 0, replaced: Int = 0, removed: Int = 0, nested: Boolean = false,
) {
    val rows = if (removed == 0) 64 else 63
    fun rowId(index: Int) = if (removed != 0 && index + 2 >= removed) index + 3 else index + 2
    val height = if (width == 320f) 20f else 40f
    val buf = ByteBuffer.allocate(8192).order(ByteOrder.LITTLE_ENDIAN)
    buf.putLong(revision + 1).putInt(1).put(if (whole) 1 else 0)
    buf.putInt(1).putInt(1)
    for (id in intArrayOf(removed, renewed)) {
        if (id == 0) buf.putInt(0) else buf.putInt(1).putInt(id)
    }
    buf.putInt(rows + 1 + columns)
    fun generationOf(id: Int) = if (id == replaced) 2 else 1
    fun children(level: Int) {
        if (level < columns) {
            buf.putInt(1).putInt(100 + level)
        } else {
            buf.putInt(rows)
            repeat(rows) { buf.putInt(rowId(it)) }
        }
    }
    fun port() {
        buf.putInt(1).put((MASK_GEOM or MASK_CHILDREN or MASK_SCROLL).toByte())
        buf.putInt(generationOf(1)).put(kind.toByte()).put(ROLE_LIST.toByte()).putInt(FLAG_SCROLLS).putInt(0)
        buf.putFloat(0f).putFloat(0f).putFloat(width).putFloat(200f)
        buf.put(if (top == null) 16 else 24)
        if (top != null) buf.putFloat(top)
        buf.putFloat(width).putFloat(rows * height + columns * 12f).putFloat(0f).putFloat(0f)
        children(0)
    }
    // The narrower layout delivers row 40 first, before its siblings, columns and scroll view.
    if (width == 320f) port()
    fun parent(level: Int) = if (level == 0) 1 else 99 + level
    repeat(rows) {
        val index = (it + 40) % rows
        val text = "Row $index has enough words to wrap".toByteArray()
        val id = rowId(index)
        buf.putInt(id).put((MASK_GEOM or MASK_TEXT_STR).toByte())
        buf.putInt(generationOf(id)).put(KIND_TEXT.toByte()).put(0).putInt(0).putInt(parent(columns))
        buf.putFloat(0f).putFloat(index * height).putFloat(width).putFloat(height).put(0)
        buf.putInt(text.size).put(text)
    }
    repeat(columns) { level ->
        buf.putInt(100 + level).put((MASK_GEOM or MASK_CHILDREN).toByte())
        buf.putInt(1).put(KIND_BOX.toByte()).put(0).putInt(if (nested) FLAG_SCROLLS else 0).putInt(parent(level))
        buf.putFloat(0f).putFloat(12f).putFloat(width).putFloat(rows * height + (columns - level - 1) * 12f).put(0)
        children(level + 1)
    }
    if (width != 320f) port()
    repeat(4) { buf.putInt(0) }
    if (placed) buf.put("EXLP".toByteArray()).putInt(1).putInt(1).putInt(1).putInt(0)
    applyDelta(buf.bytes())
}

internal fun testReadingRowAfterResize() {
    val scene = SceneState()
    scene.readingLayout(320f, whole = true)
    scene.nodes.getValue(1).scrollY = scene.nodes.getValue(42).y + 7f
    scene.readingLayout(160f)
    val offset = scene.nodes.getValue(1).scrollY
    requireHybridEquals(1607f, offset, "expected row 40 at 7, saw row ${(offset / 40).toInt()} at ${offset % 40}")
    val offsets = mutableListOf<Float>()
    val reports = CanvasScrollReports(scene) { _, y -> offsets.add(y) }
    reports.queueWrites(0)
    reports.sendPending(0)
    requireHybridEquals(listOf(1607f), offsets, "report the corrected position once")
    check(!reports.owesEnd) { "a layout correction owes no scrollend" }
    scene.readingLayout(320f, whole = true)
    requireHybridEquals(807f, scene.nodes.getValue(1).scrollY, "whole refresh restores the same row")

    scene.trackScrollMotion { it.id == 1 }
    scene.readingLayout(160f)
    requireHybridEquals(807f, scene.nodes.getValue(1).scrollY, "a drag or fling keeps its offset")
    scene.trackScrollMotion { false }
    scene.readingLayout(320f, top = 123f)
    requireHybridEquals(123f, scene.nodes.getValue(1).scrollY, "a new app position wins")
    reports.queueWrites(0)
    check(reports.owesEnd) { "an app write still owes scrollend" }
    scene.readingLayout(160f, top = 123f)
    requireHybridEquals(243f, scene.nodes.getValue(1).scrollY, "an unchanged position lets row 6 move")
    scene.nodes.getValue(1).scrollY = 271f
    scene.readingLayout(320f)
    requireHybridEquals(139f, scene.nodes.getValue(1).scrollY, "a shorter row keeps its last point visible")
    scene.readingLayout(160f)
    requireHybridEquals(259f, scene.nodes.getValue(1).scrollY, "rows can arrive before their list")
    scene.nodes.getValue(1).scrollY = 0f
    scene.readingLayout(320f)
    requireHybridEquals(0f, scene.nodes.getValue(1).scrollY, "the start stays at the start")
}

internal fun testReadingRowArrival() {
    for (columns in 0..1) {
        val scene = SceneState()
        val inset = columns * 12f
        scene.readingLayout(320f, whole = true, columns = columns, removed = 2)
        val list = scene.nodes.getValue(1)
        list.scrollY = 787f + inset
        scene.readingLayout(320f, columns = columns)
        requireHybridEquals(807f + inset, list.scrollY, "a row that arrives above the reader")
        scene.readingLayout(320f, columns = columns, removed = 2)
        requireHybridEquals(787f + inset, list.scrollY, "a row that leaves above the reader")
        list.scrollY = 0f
        scene.readingLayout(320f, columns = columns)
        requireHybridEquals(0f, list.scrollY, "a reader at the start sees the new row")
    }
}

internal fun testReadingRowInColumns() {
    // Duo Lab puts the items in a column and the document paragraphs one level deeper.
    for (columns in 1..2) {
        val scene = SceneState()
        val inset = columns * 12f
        scene.readingLayout(320f, whole = true, columns = columns)
        scene.nodes.getValue(1).scrollY = 807f + inset
        scene.readingLayout(160f, columns = columns)
        requireHybridEquals(1607f + inset, scene.nodes.getValue(1).scrollY, "row 40 in $columns columns")
        scene.readingLayout(320f, whole = true, columns = columns)
        requireHybridEquals(807f + inset, scene.nodes.getValue(1).scrollY, "whole scene in $columns columns")
    }
}

internal fun testReadingRowPlacedList() {
    val scene = SceneState()
    scene.placements.attach({}) {}
    scene.readingLayout(320f, whole = true, placed = true)
    scene.placements.commit(scene)
    val list = scene.nodes.getValue(1)
    list.scrollY = 807f
    scene.readingLayout(160f, placed = true)
    check(scene.placements.owns(list))
    requireHybridEquals(807f, list.scrollY, "placement owns the offset")
    check(scene.scrollRequests?.get(1)?.reportDue != true)
}

internal fun testReadingRowReparented() {
    val scene = SceneState()
    scene.readingLayout(320f, whole = true)
    scene.nodes.getValue(1).scrollY = 807f
    scene.readingLayout(160f, columns = 1)
    requireHybridEquals(1619f, scene.nodes.getValue(1).scrollY, "row 40 moved inside a column")
}

internal fun testReadingRowBox() {
    val scene = SceneState()
    scene.readingLayout(320f, whole = true, kind = KIND_BOX)
    scene.nodes.getValue(1).scrollY = 807f
    scene.readingLayout(160f, kind = KIND_BOX)
    requireHybridEquals(1607f, scene.nodes.getValue(1).scrollY, "scrollable box")
}

internal fun testReadingRowRetirement() {
    fun reader() = SceneState().apply {
        readingLayout(320f, whole = true)
        nodes.getValue(1).scrollY = 807f
    }
    val removed = reader()
    removed.readingLayout(160f, removed = 42)
    requireHybridEquals(807f, removed.nodes.getValue(1).scrollY, "a sibling cannot take over a removed row")

    for (id in listOf(42, 1)) {
        val renewed = reader()
        renewed.readingLayout(160f, renewed = id)
        requireHybridEquals(if (id == 1) 0f else 807f, renewed.nodes.getValue(1).scrollY, "renewed mount $id")
        val replaced = reader()
        replaced.readingLayout(160f, replaced = id)
        requireHybridEquals(807f, replaced.nodes.getValue(1).scrollY, "replacement mount $id")
    }
}

internal fun testReadingRowNestedScroll() {
    for (inside in listOf(true, false)) {
        val scene = SceneState()
        scene.readingLayout(320f, whole = true, columns = 1, nested = inside)
        scene.nodes.getValue(1).scrollY = 819f
        scene.readingLayout(160f, whole = true, columns = 1, nested = !inside)
        requireHybridEquals(819f, scene.nodes.getValue(1).scrollY, "a row cannot cross a scroll boundary")
    }
}

internal fun testReadingRowClamp() {
    for (top in listOf(null, 2360f)) {
        val scene = SceneState()
        scene.readingLayout(160f, whole = true, top = top)
        val offsets = mutableListOf<Float>()
        val reports = CanvasScrollReports(scene) { _, y -> offsets.add(y) }
        scene.queueScrollWrites(null, 0)
        scene.nodes.getValue(1).scrollY = 2360f
        scene.readingLayout(320f, top = top)
        reports.queueWrites(0)
        reports.sendPending(0)
        requireHybridEquals(listOf(1080f), offsets, "report the clamped offset once")
        check(!reports.owesEnd) { "clamping a resized list with scrollTop $top owes no scrollend" }
    }
}

internal fun testReadingRowDeferredWrite() {
    val scene = SceneState()
    scene.readingLayout(320f, whole = true, top = 807f)
    val offsets = mutableListOf<Float>()
    val reports = CanvasScrollReports(scene) { _, y -> offsets.add(y) }
    scene.nodes.getValue(1).opacity = 0f
    reports.queueWrites(0)
    check(!reports.owesEnd && scene.scrollRequests?.get(1)?.reportDue == true)
    scene.readingLayout(160f, top = 807f)
    scene.nodes.getValue(1).opacity = 1f
    reports.queueWrites(0)
    reports.sendPending(0)
    requireHybridEquals(listOf(1607f), offsets, "report the final position after the hidden write")
    check(reports.owesEnd) { "resizing cannot cancel the authored scrollend" }
}
