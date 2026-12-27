package exact.android

import exact.android.ExactPredictiveBack.StackFrame
import exact.android.ExactPredictiveBack.StackTarget

internal const val PAGE_SLIDE_MS = 300L
private const val SLIDE_DP = 30f
private const val FADE_OUT = 0.35f

/**
 * A page that opens or closes without a finger on it. Both pages move the same short way. The old one
 * fades out before the new one fades in, as in Material's forward and backward transition:
 * https://m3.material.io/styles/motion/transitions/transition-patterns
 */
internal class PageSlide {
    /** How far the new page has to go to its place, in dp. It is 0 while no page slides. */
    private var way = 0f
    private var closing = false

    /** The visits of the page that a change is about to remove and of the one beneath it. */
    private var leaving: LongArray? = null
    val running get() = way != 0f

    /** The top page, if the change that removes these nodes lets it slide away. */
    fun leave(scene: SceneState, removed: IntArray, density: Float): SceneNode? {
        leaving = null
        val top = scene.entries.singleOrNull { it.isBackTop } ?: return null
        if (top.nodeId !in removed) return null
        val beneath = scene.beneath(top) ?: return null
        // Its picture is drawn where the page beneath is.
        fun origin(page: SceneEntry) = ExactPredictiveBack.absOriginPx(scene, page.nodeId, density)
        if (origin(top) != origin(beneath)) return null
        val node = scene.nodes[top.nodeId]?.takeIf { !it.isCovered && scene.canSlide(it, density) } ?: return null
        leaving = longArrayOf(top.visit, beneath.visit)
        return node
    }

    fun takeLeaving() = leaving.also { leaving = null }

    /** The page that has come into view because the page above it left. */
    fun close(scene: SceneState, left: LongArray, density: Float): StackTarget? {
        val (gone, visit) = left
        if (scene.entries.any { it.visit == gone }) return null
        val page = scene.entries.singleOrNull { it.visit == visit && it.selected } ?: return null
        val node = scene.nodes[page.nodeId]?.takeIf { !it.isCovered && scene.canSlide(it, density) } ?: return null
        begin(node, closing = true)
        return StackTarget(ExactPredictiveBack.UNSET_VISIT, 0, intArrayOf(node.id), backGuarded = false)
    }

    /** `page` over the one that was in view before, if the change has just opened it there. */
    fun open(scene: SceneState, page: StackTarget?, before: LongArray, density: Float): StackTarget? {
        if (page == null || page.outgoingVisit in before) return null
        val node = scene.nodes[page.outgoingNodeId] ?: return null
        val beneath = scene.beneath(scene.entryByNode[node.id] ?: return null) ?: return null
        val old = scene.nodes[beneath.nodeId] ?: return null
        // A replacement and a switch of tabs have another page beneath them.
        if (beneath.visit !in before || !old.isCovered || !ExactPredictiveBack.isPaintedBefore(scene, old.id, node.id)) return null
        if (!scene.canSlide(node, density) || !scene.canSlide(old, density)) return null
        begin(node, closing = false)
        return page.over(intArrayOf(old.id))
    }

    private fun begin(page: SceneNode, closing: Boolean) {
        this.closing = closing
        way = if (closing != (page.flags and FLAG_LAYOUT_RTL != 0)) -SLIDE_DP else SLIDE_DP
    }

    fun frame(elapsed: Float, density: Float): StackFrame {
        val moved = ExactPredictiveBack.easeProgress(elapsed)
        val old = -way * density * moved
        val new = way * density * (1f - moved)
        val oldAlpha = (1f - elapsed / FADE_OUT).coerceAtLeast(0f)
        val newAlpha = ((elapsed - FADE_OUT) / (1f - FADE_OUT)).coerceAtLeast(0f)
        return StackFrame(
            outgoingTxPx = if (closing) old else new,
            outgoingTyPx = 0f,
            outgoingScale = 1f,
            pivotXPx = 0f,
            pivotYPx = 0f,
            cornerRadiusPx = 0f,
            scrimAlpha = 0f,
            borderAlpha = 0f,
            incomingTxPx = if (closing) new else old,
            incomingScale = 1f,
            outgoingAlpha = if (closing) oldAlpha else newAlpha,
            incomingAlpha = if (closing) newAlpha else oldAlpha,
            slides = true,
        )
    }

    fun end() {
        way = 0f
    }
}

/** The page right under `page` in the same outlet, unless one of them is a sheet, a modal or a column. */
private fun SceneState.beneath(page: SceneEntry): SceneEntry? =
    entries.filter { it.selected && it.outlet == page.outlet && it.order < page.order }.maxByOrNull { it.order }
        ?.takeIf { it.isPlain && page.isPlain }

private val SceneEntry.isPlain
    get() = !isPlaceholder && presentation == 0 && modalGroup == 0 && colW == 0f

private fun SceneState.canSlide(page: SceneNode, density: Float): Boolean =
    page.shownWidth > 0f && page.shownHeight > 0f &&
        maxOf(page.shownWidth, page.shownHeight) * density <= MAX_EXIT_RENDER_NODE_PX && isDrawn(page)

/** Whether the canvas draws all of the page. A field, a video or another view of its own would stay in place. */
internal fun SceneState.isDrawn(node: SceneNode): Boolean = when (node.kind) {
    KIND_FIELD, KIND_VIDEO, KIND_FRAME, KIND_NATIVE_VIEW -> false
    else -> !(NATIVE_CONTROLS && node.nativeControl) &&
        node.children.all { id -> nodeById(id)?.let { it.isDialogRoot || isDrawn(it) } != false }
}
