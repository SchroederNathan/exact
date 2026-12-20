package exact.android

import android.widget.OverScroller
import java.nio.ByteBuffer
import kotlin.math.roundToInt

internal const val LIST_REVEALS = true

internal data class RowDestination(val left: Float, val top: Float, val initialY: Float, val rowY: Float)

// Only a successful final measurement can already include a deferred correction.
internal fun SceneState.landRow(node: SceneNode, gesture: Any?, end: RowDestination): Boolean {
    node.scrollX = end.left
    node.scrollY = end.top
    return LIST_PLACEMENT && !node.reportsScrollX && placements.owns(node) &&
        placements.acknowledgeLanding(this, node, gesture, end.initialY, end.rowY)
}

private data class ListStep(val owner: SceneNode, val left: Float, val top: Float, val rowY: Float)

private class RowReveal(
    val id: Int,
    val generation: Int,
    val token: Any,
    val block: Int,
    val inline: Int,
    val offset: Float?,
    val edges: Map<Int, FloatArray>,
) {
    // Resolve the complete chain before moving anything. A hidden outer scroller
    // must not let an inner view move under a closed dialog or a retired route.
    fun steps(scene: SceneState, root: Int, settled: Boolean = false): List<ListStep> {
        val row = scene.nodes[id] ?: return emptyList()
        if (row.generation != generation || row.inputToken !== token || row.width <= 0f || row.height <= 0f) return emptyList()
        val margin = edges[id]
        var x = -(margin?.get(3) ?: 0f)
        var y = -(margin?.get(0) ?: 0f)
        val width = (row.width - x + (margin?.get(1) ?: 0f)).coerceAtLeast(0f)
        val height = (row.height - y + (margin?.get(2) ?: 0f)).coerceAtLeast(0f)
        val steps = ArrayList<ListStep>()
        val attached = scene.walkScrollChain(row, root) { node ->
            val container = node !== row && node.isScrollable
            if (container && node.inert) {
                x -= node.scrollX
                y -= node.scrollY
            } else if (container && (offset == null || steps.isEmpty())) {
                if (node.width <= 0f || node.height <= 0f) return emptyList()
                val padding = edges[node.id]
                val across = node.canScrollX && !node.canScrollY
                val left = when {
                    offset == null -> revealOffset(node.scrollX, node.width, x, x + width, inline,
                        padding?.get(3) ?: 0f, padding?.get(1) ?: 0f)
                    across -> x + offset
                    else -> node.scrollX
                }.coerceIn(0f, node.maxScrollX)
                val top = when {
                    offset == null -> revealOffset(node.scrollY, node.height, y, y + height, block,
                        padding?.get(0) ?: 0f, padding?.get(2) ?: 0f)
                    across -> node.scrollY
                    else -> y + offset
                }.coerceIn(0f, node.maxScrollY)
                steps.add(ListStep(node, left, top, y))
                // On the last frame the inner scrollers have already landed.
                // Measurements can shift the row under their settled offsets.
                x -= if (settled) node.scrollX else left
                y -= if (settled) node.scrollY else top
            }
            x += scene.revealX(node)
            y += scene.revealY(node)
        }
        return if (attached) steps else emptyList()
    }

    fun landing(scene: SceneState, root: Int, owner: Int, gen: Int, initialY: Float): ListLanding = {
        steps(scene, root, settled = true).firstOrNull { it.owner.id == owner && it.owner.generation == gen }?.let {
            RowDestination(it.left, it.top, initialY, it.rowY)
        }
    }
}

internal fun SceneState.revealRows(
    buf: ByteBuffer,
    fingerDown: Boolean,
    dragId: Int,
    reportDrag: (SceneNode) -> Unit,
    glideId: Int,
    stopGlide: () -> Unit,
    root: Int = 0,
    move: (SceneNode, Float, Float, ListLanding?) -> Unit,
) {
    var edges = HashMap<Int, FloatArray>()
    while (buf.hasRemaining()) {
        val id = buf.int
        val kind = buf.int
        if (kind == 0) {
            edges[id] = FloatArray(4) { buf.int / 64f }
            continue
        }
        val block = buf.int
        val inline = buf.int
        val smooth = buf.int == 1
        buf.int
        val row = nodes[id]
        if (row != null) {
            val reveal = RowReveal(
                id, row.generation, row.inputIdentity(), block, inline,
                if (kind == 2) Float.fromBits(block) else null, edges,
            )
            // The new destination can be exactly where a previous glide is passing.
            val steps = reveal.steps(this, root).filter { step ->
                val moving = step.left != step.owner.scrollX || step.top != step.owner.scrollY
                if (!moving && step.owner.id == glideId) stopGlide()
                moving
            }
            for ((owner, left, top, rowY) in steps) {
                if (owner.id == dragId) {
                    reportDrag(owner)
                    break
                }
                // One OverScroller drives the canvas. Finish inner moves before
                // animating the outermost move, which depends on their endpoints.
                val animate = smooth && !fingerDown && !buf.hasRemaining() && owner === steps.last().owner
                val landing = if (animate) reveal.landing(this, root, owner.id, owner.generation, rowY) else null
                move(owner, left, top, landing)
            }
        }
        edges = HashMap()
    }
}

internal fun ExactCanvasView.startListScroll(scroller: OverScroller, node: SceneNode, x: Float, y: Float, density: Float) {
    // Only a windowed list can have discarded the rows at the current offset.
    if (LIST_PLACEMENT && scene.placements.owns(node)) {
        node.scrollX = node.scrollX.coerceIn(x - node.width / 4f, x + node.width / 4f)
        node.scrollY = node.scrollY.coerceIn(y - node.height / 4f, y + node.height / 4f)
        scrolledLocally(node)
    }
    val sx = (node.scrollX * density).roundToInt()
    val sy = (node.scrollY * density).roundToInt()
    scroller.startScroll(sx, sy, (x * density).roundToInt() - sx, (y * density).roundToInt() - sy)
}

// A new window can remove the destination row while its owner stays visible.
internal fun SceneState.glideOwner(hit: CanvasHitResult?, id: Int, root: Int): SceneNode? =
    nodes[id]?.takeIf { hit?.live(this, id, root) == true }
