package exact.android

import java.nio.ByteBuffer
import kotlin.math.roundToInt

/**
 * Session-scoped `Table::Transform` (`EXTF`) state and decoder compiled into Android APKs
 * declaring translation, planar rotation or sticky positioning (`--has-transforms == 1`, `P9`, `P12`).
 */
internal class ExactTransforms {
    internal class Entry(
        var tx: Float,
        var ty: Float,
        var txPct: Float,
        var tyPct: Float,
        var tz: Float,
        var angle: Float,
    ) : BoxListEntry() {
        var rotated: GestureController.TransformState? =
            if (angle != 0f) GestureController.TransformState() else null

        fun update(tx: Float, ty: Float, txPct: Float, tyPct: Float, tz: Float, angle: Float): Boolean {
            val changed = this.tx != tx || this.ty != ty || this.txPct != txPct ||
                this.tyPct != tyPct || this.tz != tz || this.angle != angle
            this.tx = tx
            this.ty = ty
            this.txPct = txPct
            this.tyPct = tyPct
            this.tz = tz
            this.angle = angle
            if (angle != 0f) {
                if (rotated == null) rotated = GestureController.TransformState()
            } else {
                rotated = null
            }
            return changed
        }
    }

    private var entryChunks: Array<Array<Entry?>?> = emptyArray()
    private var entryChunkCounts: IntArray = SceneNode.EMPTY_INTS
    private val entries = HashMap<Int, Entry>(16)
    private var lastId: Int = 0
    private var lastEntry: Entry? = null
    internal var version: Int = 0
        private set

    private var sticky: HashMap<Int, SceneState>? = null

    fun updateSticky(scene: SceneState, node: SceneNode): Boolean {
        val changed = if (node.isScrollable || node.scrollFlags.toInt() and 128 == 0) {
            sticky?.remove(node.id) != null
        } else {
            val pinned = sticky ?: HashMap<Int, SceneState>().also { sticky = it }
            pinned.put(node.id, scene) == null
        }
        if (changed) version++
        return changed
    }

    fun clear() {
        if (entries.isNotEmpty() || !sticky.isNullOrEmpty()) version++
        sticky = null
        entries.clear()
        entryChunks = emptyArray()
        entryChunkCounts = SceneNode.EMPTY_INTS
        lastId = 0
        lastEntry = null
    }

    fun removeNode(id: Int): Boolean {
        val unpinned = sticky?.remove(id) != null
        val removed = entries.remove(id)
        clearChunkSlot(id)
        if (entries.isEmpty() && entryChunks.isNotEmpty()) {
            entryChunks = emptyArray()
            entryChunkCounts = SceneNode.EMPTY_INTS
        }
        if (id == lastId) {
            lastId = 0
            lastEntry = null
        }
        if (removed != null || unpinned) version++
        return removed != null || unpinned
    }

    private fun clearChunkSlot(id: Int) {
        val chunks = entryChunks
        val ci = id ushr CHUNK_SHIFT
        if (id >= 0 && ci < chunks.size) {
            val chunk = chunks[ci]
            val slot = id and CHUNK_MASK
            if (chunk != null && chunk[slot] != null) {
                chunk[slot] = null
                if (--entryChunkCounts[ci] <= 0) {
                    entryChunkCounts[ci] = 0
                    chunks[ci] = null
                }
            }
        }
    }

    private fun putEntry(id: Int, entry: Entry) {
        entries[id] = entry
        if (id in 0 until DENSE_LIMIT) {
            val ci = id ushr CHUNK_SHIFT
            var chunks = entryChunks
            if (ci >= chunks.size) {
                val cap = maxOf(4, Integer.highestOneBit(ci) shl 1).coerceAtMost(DENSE_CHUNKS)
                chunks = chunks.copyOf(cap)
                entryChunks = chunks
                entryChunkCounts = entryChunkCounts.copyOf(cap)
            }
            val chunk = chunks[ci] ?: arrayOfNulls<Entry>(CHUNK_SIZE).also { chunks[ci] = it }
            val slot = id and CHUNK_MASK
            if (chunk[slot] == null) entryChunkCounts[ci]++
            chunk[slot] = entry
        }
        if (id == lastId) lastEntry = entry
    }

    internal fun entryOf(id: Int): Entry? {
        if (entries.isEmpty()) return null
        val chunks = entryChunks
        val ci = id ushr CHUNK_SHIFT
        if (id >= 0 && ci < chunks.size) {
            val chunk = chunks[ci]
            if (chunk != null) return chunk[id and CHUNK_MASK]
            return null
        }
        if (id == lastId) return lastEntry
        val found = entries[id]
        lastId = id
        lastEntry = found
        return found
    }

    internal fun chunkTableSlotsForTest(): Int {
        var total = entryChunks.size
        for (c in entryChunks) if (c != null) total += c.size
        return total
    }

    fun hasAuthoredTransform(id: Int): Boolean = entryOf(id) != null

    fun hasTransform(id: Int): Boolean = hasAuthoredTransform(id) || sticky?.containsKey(id) == true

    fun addStickyTo(ids: MutableSet<Int>) {
        sticky?.let { ids.addAll(it.keys) }
    }

    fun dx(node: SceneNode): Float {
        val e = entryOf(node.id) ?: return 0f
        val v = e.tx + node.shownWidth * e.txPct * 0.01f
        return if (v.isFinite()) v else 0f
    }

    fun authoredDy(node: SceneNode): Float {
        val e = entryOf(node.id) ?: return 0f
        val v = e.ty + node.shownHeight * e.tyPct * 0.01f
        return if (v.isFinite()) v else 0f
    }

    fun dy(node: SceneNode): Float = dy(node, 0f)

    fun dy(node: SceneNode, density: Float, canvas: ExactCanvasView? = null): Float {
        val y = authoredDy(node)
        if (node.scrollFlags.toInt() and 128 == 0) return y
        return y + (sticky?.get(node.id)?.stickyOffset(node, density, canvas) ?: 0f)
    }

    // LLP 1263.004 D1. Measure the natural top in the nearest port, but
    // limit travel in the immediate parent's coordinates.
    private fun SceneState.stickyOffset(node: SceneNode, density: Float, canvas: ExactCanvasView?): Float {
        var parent = nodeById(node.parentId) ?: return 0f
        val bottom = if (parent.isScrollable) parent.contentHeight else parent.shownHeight
        val travel = (bottom - node.shownHeight - node.shownY).coerceAtLeast(0f)
        var top = node.shownY
        repeat(MAX_SCENE_DEPTH) {
            if (parent.isScrollable) {
                val scroll = shownScrollY(parent)
                // PixelGrid.scrolled keeps fractional placement and rounds only the drag.
                // Uniform and a viewport with a native overlay round the whole offset.
                val edge = when {
                    density == 0f -> scroll
                    canvas == null || (UNIFORM && uniform.draws) || canvas.nodeHasRenderOverlay(parent.id) ||
                        (BOX_LISTS && transforms.list(parent.id) != null) -> (scroll * density).roundToInt() / density
                    else -> {
                        val drag = parent.inputToken?.scroll?.y ?: 0.0
                        (scroll - drag + (drag * density).roundToInt() / density.toDouble()).toFloat()
                    }
                }
                return (edge - top).coerceIn(0f, travel)
            }
            top += parent.shownY
            parent = nodeById(parent.parentId) ?: return 0f
        }
        return 0f
    }

    fun txPct(id: Int): Float = entryOf(id)?.txPct ?: 0f

    fun tyPct(id: Int): Float = entryOf(id)?.tyPct ?: 0f

    fun angle(id: Int): Float = entryOf(id)?.angle ?: 0f

    fun visual(id: Int, base: GestureController.TransformState?): GestureController.TransformState? {
        val entry = entryOf(id) ?: return base
        val out = entry.rotated ?: return base
        out.tx = base?.tx ?: 0f
        out.ty = base?.ty ?: 0f
        out.scale = base?.scale ?: 1f
        out.scaleY = base?.scaleY ?: 1f
        out.rotateDeg = entry.angle + (base?.rotateDeg ?: 0f)
        out.opacity = base?.opacity ?: 1f
        out.heightOverride = base?.heightOverride ?: Float.NaN
        out.opacityOverride = base?.opacityOverride ?: Float.NaN
        return out
    }

    fun forEachNodeId(fn: (Int) -> Unit) {
        for (id in entries.keys) fn(id)
        sticky?.keys?.forEach(fn)
    }

    fun applyTail(buf: ByteBuffer, scene: SceneState): Boolean {
        if (buf.remaining() < 4) return false
        val startPos = buf.position()
        if (buf.int != TRANSFORM_TAIL_MAGIC) {
            buf.position(startPos)
            return false
        }
        check(buf.remaining() >= 9) { "truncated EXTF transform tail header" }
        val flags = buf.get().toInt()
        check(flags in 0..(if (BOX_LISTS) 7 else 3)) { "unknown EXTF flags" }
        val whole = flags and 1 != 0
        val angles = flags and 2 != 0
        val remCount = buf.int
        check(remCount >= 0 && remCount <= buf.remaining() / 4) {
            "truncated EXTF removals: count=$remCount remaining=${buf.remaining()}"
        }
        val remStart = buf.position()
        buf.position(remStart + remCount * 4)
        check(buf.remaining() >= 4) { "truncated EXTF upsert count" }
        val upsertCount = buf.int
        val base = if (angles) 28 else 24
        val lists = BOX_LISTS && flags and 4 != 0
        val stride = base + if (lists) 36 else 0
        check(upsertCount >= 0 && upsertCount <= buf.remaining() / stride) {
            "truncated EXTF upserts: count=$upsertCount remaining=${buf.remaining()}"
        }
        val upsertStart = buf.position()
        // Validate every float before mutating state so malformed payloads fail closed (P13).
        var scan = upsertStart
        for (i in 0 until upsertCount) {
            check(buf.getFloat(scan + 4).isFinite() &&
                buf.getFloat(scan + 8).isFinite() &&
                buf.getFloat(scan + 12).isFinite() &&
                buf.getFloat(scan + 16).isFinite() &&
                buf.getFloat(scan + 20).isFinite() &&
                (!angles || buf.getFloat(scan + 24).isFinite())
            ) { "non-finite EXTF transform value" }
            if (lists) {
                check(buf.getInt(scan + base) in 0..1)
                for (j in 1..8) check(buf.getFloat(scan + base + 4 * j).isFinite())
            }
            scan += stride
        }
        buf.position(upsertStart + upsertCount * stride)

        var topologyChanged = false
        var valueChanged = false
        if (whole && entries.isNotEmpty()) {
            for (id in entries.keys) scene.markEnclosingRowDirty(id)
            entries.clear()
            entryChunks = emptyArray()
            entryChunkCounts = SceneNode.EMPTY_INTS
            lastId = 0
            lastEntry = null
            topologyChanged = true
            valueChanged = true
        }
        for (i in 0 until remCount) {
            val id = buf.getInt(remStart + i * 4)
            val removed = entries.remove(id)
            if (removed != null) {
                clearChunkSlot(id)
                if (id == lastId) {
                    lastId = 0
                    lastEntry = null
                }
                scene.markEnclosingRowDirty(id)
                topologyChanged = true
                valueChanged = true
            }
        }
        var lastDirtyParent = 0
        var off = upsertStart
        for (i in 0 until upsertCount) {
            val id = buf.getInt(off)
            val tx = buf.getFloat(off + 4)
            val ty = buf.getFloat(off + 8)
            val txPct = buf.getFloat(off + 12)
            val tyPct = buf.getFloat(off + 16)
            val tz = buf.getFloat(off + 20)
            val angle = if (angles) buf.getFloat(off + 24) else 0f
            val list = if (lists && buf.getInt(off + base) == 1) off + base + 4 else -1
            off += stride
            val nonZero = list >= 0 || tx != 0f || ty != 0f || txPct != 0f || tyPct != 0f || tz != 0f || angle != 0f
            if (nonZero) {
                val existing = entryOf(id)
                if (existing == null) {
                    val entry = Entry(tx, ty, txPct, tyPct, tz, angle)
                    if (BOX_LISTS) entry.updateList(buf, list)
                    putEntry(id, entry)
                    topologyChanged = true
                    valueChanged = true
                    scene.markEnclosingRowDirty(id)
                } else {
                    val prevAngle = existing.angle
                    val changed = existing.update(tx, ty, txPct, tyPct, tz, angle)
                    val relisted = BOX_LISTS && existing.updateList(buf, list)
                    if (changed || relisted) {
                        valueChanged = true
                        if (prevAngle != angle || relisted) {
                            scene.markEnclosingRowDirty(id)
                        } else {
                            // Pure translation update: dirty enclosing parent once, keeping
                            // the translated node's own cached RenderNode display list intact.
                            val pid = scene.nodeById(id)?.parentId ?: 0
                            if (pid != 0 && pid != lastDirtyParent) {
                                lastDirtyParent = pid
                                val parent = scene.nodeById(pid)
                                if (parent != null && !parent.isScrollable) scene.markEnclosingRowDirty(pid)
                            }
                        }
                    }
                }
            } else {
                val removed = entries.remove(id)
                if (removed != null) {
                    clearChunkSlot(id)
                    if (id == lastId) {
                        lastId = 0
                        lastEntry = null
                    }
                    topologyChanged = true
                    valueChanged = true
                    scene.markEnclosingRowDirty(id)
                }
            }
        }
        if (entries.isEmpty() && entryChunks.isNotEmpty()) {
            entryChunks = emptyArray()
            entryChunkCounts = SceneNode.EMPTY_INTS
        }
        if (valueChanged) version++
        return topologyChanged
    }

    private companion object {
        const val TRANSFORM_TAIL_MAGIC = 0x45585446
        const val CHUNK_SHIFT = 8
        const val CHUNK_SIZE = 1 shl CHUNK_SHIFT
        const val CHUNK_MASK = CHUNK_SIZE - 1
        const val DENSE_LIMIT = 1 shl 16
        const val DENSE_CHUNKS = DENSE_LIMIT ushr CHUNK_SHIFT
    }
}
