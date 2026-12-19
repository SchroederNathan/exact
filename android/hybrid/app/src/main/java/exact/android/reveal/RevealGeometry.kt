package exact.android

// Both reveal formats resolve the displayed translation and route column at each level.
internal fun SceneState.revealX(node: SceneNode) = node.x + transforms.dx(node) + (columnOf(node.id)?.colX ?: 0f)
internal fun SceneState.revealY(node: SceneNode) = node.y + transforms.dy(node)

internal fun revealOffset(
    current: Float, port: Float, low: Float, high: Float,
    alignment: Int, start: Float = 0f, end: Float = 0f,
): Float {
    val spare = (port - (high - low)).coerceAtLeast(0f)
    val scale = if (start + end > spare) spare / (start + end) else 1f
    val lo = low - start * scale
    val hi = high + end * scale
    return when (alignment) {
        0 -> lo
        1 -> (lo + hi - port) / 2f
        2 -> hi - port
        else -> {
            val before = lo < current
            val after = hi > current + port
            if (before == after) current else if (before == (hi - lo <= port)) lo else hi - port
        }
    }
}
