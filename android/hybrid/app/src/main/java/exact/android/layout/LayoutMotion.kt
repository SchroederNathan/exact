package exact.android

import android.animation.ValueAnimator
import android.view.Choreographer
import java.nio.ByteBuffer

// One sample buffer per moving node. A NaN at the start of a channel means
// it has settled, so the committed property takes over immediately.
private enum class LayoutChannel(val bit: Int, val offset: Int) {
    BOX(2, 0), TRANSLATION(8, 4), OPACITY(16, 8);

    fun key(id: Int) = (id.toLong() shl 2) or ordinal.toLong()
}
private val channels = LayoutChannel.values()

private fun SceneNode.playing(channel: LayoutChannel): Boolean =
    layoutSample?.getOrNull(channel.offset)?.isFinite() == true

internal const val CANVAS_LAYOUT_MOTION = true
internal val SceneNode.animatingLayout get() = playing(LayoutChannel.BOX)
internal val SceneNode.animatingTranslation get() = playing(LayoutChannel.TRANSLATION)
internal val SceneNode.animatingOpacity get() = playing(LayoutChannel.OPACITY)
internal val SceneNode.shownX get() = if (animatingLayout) layoutSample!![0].toFloat() else x
internal val SceneNode.shownY get() = if (animatingLayout) layoutSample!![1].toFloat() else y
internal val SceneNode.shownWidth get() = if (animatingLayout) layoutSample!![2].toFloat().coerceAtLeast(0f) else width
internal val SceneNode.shownHeight get() = if (animatingLayout) layoutSample!![3].toFloat().coerceAtLeast(0f) else height
internal val SceneNode.shownOpacity get() =
    if (animatingOpacity) layoutSample!![8].toFloat().coerceIn(0f, 1f) else modelOpacity

internal fun SceneNode.translatedOffset(horizontal: Boolean): Float {
    val sample = checkNotNull(layoutSample)
    val axis = if (horizontal) 4 else 5
    val extent = if (horizontal) shownWidth else shownHeight
    return sample[axis].toFloat() + extent * sample[axis + 2].toFloat() * 0.01f
}

private fun SceneNode.setSample(channel: LayoutChannel, values: DoubleArray?) {
    // The node's own alpha is baked into its RenderNode display list.
    if (channel == LayoutChannel.OPACITY) renderDirty = true
    if (values == null) {
        val sample = layoutSample ?: return
        if (channel.offset >= sample.size) return
        sample[channel.offset] = Double.NaN
        if (channels.none { playing(it) }) layoutSample = null
    } else {
        val sample = layoutSample ?: DoubleArray(9) { Double.NaN }.also { layoutSample = it }
        values.copyInto(sample, channel.offset, endIndex = if (channel == LayoutChannel.OPACITY) 1 else 4)
    }
}

private object LayoutNative {
    @JvmStatic external fun create(): Long
    @JvmStatic external fun destroy(handle: Long)
    @JvmStatic external fun remove(handle: Long, id: Long)
    @JvmStatic external fun advance(handle: Long, time: Double): Boolean
    @JvmStatic external fun observe(handle: Long, id: Long, x: Double, y: Double, w: Double, h: Double,
        curve: Int, duration: Double, delay: Double, p1: Double, p2: Double, p3: Double, p4: Double): Boolean
    @JvmStatic external fun sample(handle: Long, id: Long, out: DoubleArray): Boolean
}

internal inline fun CanvasTiming.updateLayout(changed: Boolean, active: Boolean, enabled: Boolean,
    observe: (CanvasTiming?) -> Unit) {
    val timing = takeIf { enabled && (curve == 5 || duration + delay > 0f) }
    if (changed || (active && timing == null)) observe(timing)
}

private data class Vector(val x: Float, val y: Float, val w: Float, val h: Float)

internal class LayoutMotion(private val scene: SceneState) : Choreographer.FrameCallback {
    private class Slot(val id: Int, val channel: LayoutChannel, val generation: Int, val parent: Int,
        var timing: CanvasTiming, var target: Vector? = null) {
        val key = channel.key(id)
    }
    private val slots = HashMap<Long, Slot>()
    private val seen = HashSet<Long>()
    private val before = HashMap<Long, Vector>()
    private val dirty = HashSet<Long>()
    private val active = HashSet<Slot>()
    private val scratch = DoubleArray(4)
    private var handle = 0L
    private var scheduled = false
    private var topologyChanged = false
    private var invalidate: (() -> Unit)? = null

    fun onFrame(invalidate: () -> Unit) { this.invalidate = invalidate }
    fun forEachNode(visit: (Int) -> Unit) { for (slot in slots.values) visit(slot.id) }

    private fun target(node: SceneNode, channel: LayoutChannel): Vector = when (channel) {
        LayoutChannel.BOX -> Vector(node.x, node.y, node.width, node.height)
        LayoutChannel.TRANSLATION -> scene.transforms.translation(node, ::Vector)
        LayoutChannel.OPACITY -> Vector(node.modelOpacity, 0f, 0f, 0f)
    }

    fun read(node: SceneNode, buf: ByteBuffer, flags: Int) {
        for (channel in channels) {
            val key = channel.key(node.id)
            val slot = slots[key]
            if (flags and channel.bit == 0) {
                if (slot != null) remove(slot)
                continue
            }
            val timing = buf.readTiming()
            seen.add(key)
            if (slot == null || slot.generation != node.generation || slot.parent != node.parentId) {
                if (slot != null) remove(slot)
                // MOTN precedes EXTF. Seed only a surviving mount from its old
                // committed displacement, never a fresh or recycled node.
                if (slot == null && channel == LayoutChannel.TRANSLATION && node.mountedAt != scene.revision &&
                    node.id !in scene.renewed) {
                    before[key] = target(node, channel)
                }
                slots[key] = Slot(node.id, channel, node.generation, node.parentId, timing)
                scene.markEnclosingRowDirty(node.id)
                topologyChanged = true
            } else {
                slot.timing = timing
            }
            dirty.add(key)
        }
    }

    // An alpha-only update uses MASK_TEXT_STYLE without a new MOTN record.
    fun opacity(node: SceneNode, previous: Float) {
        if (node.mountedAt == scene.revision || previous == node.modelOpacity) return
        val key = LayoutChannel.OPACITY.key(node.id)
        if (key !in slots) before[key] = Vector(previous, 0f, 0f, 0f)
        dirty.add(key)
    }

    fun geometry(node: SceneNode, gen: Int, parent: Int, x: Float, y: Float, w: Float, h: Float) {
        if (gen != node.generation) {
            remove(node.id)
        } else if (parent != node.parentId) {
            for (channel in channels) {
                val key = channel.key(node.id)
                val slot = slots[key] ?: continue
                remove(slot)
                slots[key] = Slot(node.id, channel, gen, node.parentId, slot.timing)
                dirty.add(key)
            }
        } else if (x != node.x || y != node.y || w != node.width || h != node.height) {
            val key = LayoutChannel.BOX.key(node.id)
            if (key !in slots) before[key] = Vector(x, y, w, h)
            dirty.add(key)
        }
    }

    fun remove(id: Int) {
        for (channel in channels) slots[channel.key(id)]?.let { remove(it) }
    }

    private fun remove(slot: Slot) {
        slots.remove(slot.key)
        before.remove(slot.key)
        if (handle != 0L) LayoutNative.remove(handle, slot.key)
        scene.nodes[slot.id]?.setSample(slot.channel, null)
        scene.markEnclosingRowDirty(slot.id)
        if (active.remove(slot)) refreshProjection()
        topologyChanged = true
    }

    private fun refreshProjection() {
        scene.axTopologyChanged = true
        if (EXACT_NATIVE_VIEWS_ENABLED) scene.nativeViewLayoutSeq++
    }

    private fun unschedule() {
        if (scheduled) Choreographer.getInstance().removeFrameCallback(this)
        scheduled = false
    }

    fun clear() {
        unschedule()
        for (slot in slots.values) scene.nodes[slot.id]?.layoutSample = null
        if (handle != 0L) LayoutNative.destroy(handle)
        handle = 0L
        slots.clear()
        before.clear()
        dirty.clear()
        seen.clear()
        active.clear()
        topologyChanged = false
    }

    private fun observe(id: Long, box: Vector, t: CanvasTiming?) {
        check(LayoutNative.observe(handle, id, box.x.toDouble(), box.y.toDouble(), box.w.toDouble(),
            box.h.toDouble(), t?.curve ?: -1, t?.duration?.toDouble() ?: 0.0, t?.delay?.toDouble() ?: 0.0,
            t?.p1?.toDouble() ?: 0.0, t?.p2?.toDouble() ?: 0.0, t?.p3?.toDouble() ?: 0.0, t?.p4?.toDouble() ?: 0.0))
    }

    fun commit(whole: Boolean): Boolean {
        if (whole) for (slot in slots.values.filter { it.key !in seen }) remove(slot)
        seen.clear()
        if (slots.isNotEmpty() && dirty.isNotEmpty()) {
            if (handle == 0L) handle = LayoutNative.create()
            check(LayoutNative.advance(handle, System.nanoTime() * 1e-9))
            val animate = ValueAnimator.areAnimatorsEnabled()
            for (key in dirty) {
                val slot = slots[key] ?: continue
                val node = scene.nodes[slot.id] ?: continue
                val value = target(node, slot.channel)
                slot.timing.updateLayout(value != slot.target, slot in active, animate) { timing ->
                    if (slot.target == null) before[key]?.let { observe(key, it, null) }
                    if (timing == null && slot in active) refreshProjection()
                    observe(key, value, timing)
                    slot.target = value
                    active.add(slot)
                }
            }
            sample()
        }
        before.clear()
        dirty.clear()
        val changed = topologyChanged
        topologyChanged = false
        if (slots.isEmpty()) clear() else if (active.isEmpty()) unschedule()
        return changed
    }

    override fun doFrame(frameTimeNanos: Long) {
        scheduled = false
        if (handle == 0L) return
        check(LayoutNative.advance(handle, frameTimeNanos * 1e-9))
        if (!ValueAnimator.areAnimatorsEnabled()) {
            for (slot in active) slot.target?.let { observe(slot.key, it, null) }
        }
        sample()
        invalidate?.invoke()
    }

    private fun sample() {
        val iter = active.iterator()
        while (iter.hasNext()) {
            val slot = iter.next()
            val node = scene.nodes[slot.id]
            if (node != null && LayoutNative.sample(handle, slot.key, scratch)) {
                node.setSample(slot.channel, scratch)
            } else {
                node?.setSample(slot.channel, null)
                iter.remove()
            }
        }
        if (active.isNotEmpty() && !scheduled) {
            scheduled = true
            Choreographer.getInstance().postFrameCallback(this)
        }
    }
}
