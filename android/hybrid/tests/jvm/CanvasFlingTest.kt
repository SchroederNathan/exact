package exact.android

import android.graphics.Canvas
import android.graphics.RecordingCanvas
import android.graphics.RenderNode
import android.widget.EdgeEffect

internal fun testCanvasFling() {
    testScrollViewport()
    val node = SceneNode(1).apply {
        width = 100f
        height = 100f
        contentWidth = 200f
        contentHeight = 204.25f
        scrollX = 9.25f
        scrollY = 10.125f
    }
    val travel = CanvasFlingTravel()
    requireHybridEquals(1341, travel.start(false, 1341.775f), "truncate toward zero")
    requireHybridEquals(false, travel.advance(node, 0, 21, 2.625f), "eight points of travel")
    requireHybridEquals(18.125f, node.scrollY, "preserve fractional origin")
    requireHybridEquals(9.25f, node.scrollX, "leave the other axis untouched")
    requireHybridEquals(false, travel.advance(node, 0, 21, 2.625f), "repeated sample")
    requireHybridEquals(18.125f, node.scrollY, "no duplicate travel")

    node.scrollY = 100f
    node.contentHeight = 208.25f
    requireHybridEquals(false, travel.advance(node, 0, 42, 2.625f), "live extent grows")
    requireHybridEquals(108f, node.scrollY, "use the updated offset")
    requireHybridEquals(true, travel.advance(node, 0, 43, 2.625f), "stop at fractional edge")
    requireHybridEquals(108.25f, node.scrollY, "exact bottom")

    requireHybridEquals(-1341, travel.start(true, -1341.775f), "truncate reverse velocity")
    requireHybridEquals(false, travel.advance(node, -21, 0, 2.625f), "new fling starts at zero")
    requireHybridEquals(1.25f, node.scrollX, "horizontal travel")
    requireHybridEquals(true, travel.advance(node, -42, 0, 2.625f), "stop on left edge")
    requireHybridEquals(0f, node.scrollX, "left edge")
    requireHybridEquals(108.25f, node.scrollY, "vertical offset is unchanged")
}

// Model HWUI's recording boundary. A clip on the root cannot isolate stretch.
private class ViewportCanvas : Canvas() {
    var submitted: RenderNode? = null
    override fun isHardwareAccelerated() = true
    override fun drawRenderNode(node: RenderNode) {
        check(node.hasDisplayList())
        submitted = node
    }
}

private class ViewportEdge : EdgeEffect(null) {
    var idle = true
    var target: Canvas? = null
    var size = 0 to 0
    override fun isFinished() = idle
    override fun finish() { idle = true }
    override fun setSize(width: Int, height: Int) { size = width to height }
    override fun draw(canvas: Canvas): Boolean {
        target = canvas
        return true
    }
}

private fun testScrollViewport() {
    val host = ViewportCanvas()
    val node = SceneNode(1)
    val owner = node.inputIdentity()
    val edges = Array<EdgeEffect>(4) { ViewportEdge() }
    val bottom = edges[2] as ViewportEdge
    var body: Canvas? = null
    var queries = 0
    fun frame(target: SceneNode, canvas: Canvas = host, stretch: Boolean = true, native: Boolean = false): Boolean {
        host.submitted = null
        body = null
        bottom.target = null
        var overlays = 0
        val more = drawScrollViewport(
            canvas, target, owner, 91.25f, 159.75f, stretch, edges,
            underlay = {
                queries++
                native
            },
            overlay = {
                check(body != null)
                if (body === canvas) check(bottom.target == null) { "glow follows the refresh indicator" }
                else check(host.submitted != null) { "the refresh indicator follows the stretched viewport" }
                overlays++
            },
        ) {
            check(body == null)
            body = it
        }
        check(overlays == 1)
        return more
    }

    check(!frame(node) && body === host && host.submitted == null)
    check(queries == 0)
    bottom.idle = false
    check(frame(node) && queries == 1)
    check(body is RecordingCanvas && body === bottom.target && body !== host) {
        "the bottom spring must record with the scroll content, away from the fixed header"
    }
    val port = checkNotNull(host.submitted)
    check(port.width == 92 && port.height == 160 && bottom.size == (91 to 160))
    check(frame(node) && host.submitted !== port) { "a previous stretch cannot accumulate" }
    check(!frame(SceneNode(2)) && body === host && bottom.target == null)
    val replacement = SceneNode(1).apply { inputIdentity() }
    check(!frame(replacement) && body === host && bottom.target == null)
    check(frame(node, stretch = false) && body === host && bottom.target === host)
    val bitmap = Canvas()
    check(frame(node, bitmap) && body === bitmap && bottom.target === bitmap)
    check(queries == 2) { "a foreign owner, glow or software draw cannot query video geometry" }
    check(!frame(node, native = true) && body === host && bottom.target == null && bottom.idle)
    val right = edges[1] as ViewportEdge
    right.idle = false
    check(frame(node) && right.target === body && right.size == (160 to 91))
}
