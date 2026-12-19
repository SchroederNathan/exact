package exact.android

// ENTR order is local to a column or modal group. Only one ordinary column
// can use this renderer. The identity token survives recycling of unrelated rows.
internal data class PageVisit(val visit: Long, val node: Int, val generation: Int, val mount: Any)
internal data class PageBounds(val x: Float, val y: Float, val width: Float, val height: Float)
internal data class PageStack(
    val generation: Int,
    val outlet: Int,
    val parent: Int,
    val parentMount: Any?,
    val visits: List<PageVisit>,
    val box: PageBounds,
) {
    val top get() = visits.last()

    fun containsContact(scene: SceneState, density: Float, xPx: Float, yPx: Float): Boolean {
        val origin = ExactPredictiveBack.absOriginPx(scene, top.node, density)
        val localX = xPx - ExactPredictiveBack.unpackOriginX(origin)
        val localY = yPx - ExactPredictiveBack.unpackOriginY(origin)
        return localX >= 0f && localX < box.width * density && localY >= 0f && localY < box.height * density
    }

    // A replacement, a tab switch and a multi-pop all cut. A visit alone
    // cannot establish continuity after a remount or a session replacement.
    fun directionTo(next: PageStack): Int {
        if (generation != next.generation || outlet != next.outlet || parent != next.parent ||
            parentMount !== next.parentMount || box != next.box) return 0
        val difference = next.visits.size - visits.size
        if (difference != 1 && difference != -1) return 0
        for (i in 0 until minOf(visits.size, next.visits.size)) {
            if (visits[i] != next.visits[i]) return 0
        }
        return difference
    }
}

internal fun SceneState.pageStack(): PageStack? {
    val rows = entries.filter { it.selected }.sortedBy { it.order }
    val front = rows.lastOrNull() ?: return null
    val node = nodes[front.nodeId] ?: return null
    if (node.isCovered || node.inert || node.isDialogRoot || node.kind != KIND_BOX ||
        node.width <= 0f || node.height <= 0f || node.opacity != 1f ||
        node.animatingLayout || node.animatingTranslation || node.animatingOpacity ||
        node.hasGesture || node.motion?.hasTransform == true || transforms.hasTransform(node.id) ||
        ExactPredictiveBack.anyHasEditableDescendant(this, intArrayOf(node.id)) ||
        (CANVAS_KEYFRAMES && keyframes.ownsPage(node.id))) return null
    val visits = ArrayList<PageVisit>(rows.size)
    val seen = HashSet<Long>()
    val ids = HashSet<Int>()
    for ((index, entry) in rows.withIndex()) {
        if (entry.presentation != 0 || entry.modalGroup != 0 || entry.column != 0 || entry.colW != 0f ||
            entry.colX != 0f || entry.outlet != front.outlet || entry.isPlaceholder || entry.displayNone ||
            entry.nodeId == 0 || entry.visit < 0 || !seen.add(entry.visit) || !ids.add(entry.nodeId) ||
            entry.order != index || entry.isBackTop != (index == rows.lastIndex && index > 0)) return null
        val page = nodes[entry.nodeId] ?: return null
        if (page.isDialogRoot || page.parentId != node.parentId || page.isCovered != (entry !== front)) return null
        visits.add(PageVisit(entry.visit, page.id, page.generation, page.inputIdentity()))
    }
    val parent = if (node.parentId == 0) null else (nodes[node.parentId]?.inputIdentity() ?: return null)
    return PageStack(generation, front.outlet, node.parentId, parent, visits,
        PageBounds(node.x, node.y, node.width, node.height))
}

internal const val PAGE_MS = 300L
internal const val DEPARTURE_MS = 105L

// The X axis follows cubic-bezier(.2, 0, 0, 1). Both fades use elapsed time.
internal class PagePose(direction: Int, rtl: Boolean, private val exitDistance: Float = 0f) {
    val popExit = exitDistance != 0f
    private val shift = (if (rtl) -direction else direction) * 30f
    val arrival = GestureController.TransformState()
    var departureX = 0f
        private set
    var departureAlpha = 1f
        private set

    init {
        sample(0L)
    }

    fun sample(elapsedMs: Long): Boolean {
        val time = elapsedMs.coerceIn(0L, PAGE_MS)
        val progress = materialProgress(time.toFloat() / PAGE_MS)
        departureAlpha = (1f - time.toFloat() / DEPARTURE_MS).coerceAtLeast(0f)
        if (popExit) {
            departureX = exitDistance * progress
            return time < DEPARTURE_MS
        }
        departureX = -shift * progress
        arrival.tx = shift * (1f - progress)
        arrival.opacity = ((time - DEPARTURE_MS).toFloat() / (PAGE_MS - DEPARTURE_MS)).coerceAtLeast(0f)
        return time < PAGE_MS
    }

    private fun materialProgress(t: Float): Float {
        if (t == 0f || t == 1f) return t
        var lo = 0f
        var hi = 1f
        repeat(24) {
            val s = (lo + hi) * 0.5f
            val u = 1f - s
            if (0.6f * u * u * s + s * s * s < t) lo = s else hi = s
        }
        val s = (lo + hi) * 0.5f
        return s * s * (3f - 2f * s)
    }
}
