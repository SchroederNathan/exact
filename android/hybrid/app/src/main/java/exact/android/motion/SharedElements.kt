package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.PixelFormat
import android.graphics.RenderNode
import android.graphics.drawable.Drawable
import android.view.ViewGroup
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import kotlin.math.abs

internal const val SHARED_ELEMENTS = true

/** How a view transition moves by default: https://drafts.csswg.org/css-view-transitions-1/#ua-styles */
private val EASE = CanvasTiming(curve = 1, duration = 0.25f, delay = 0f, p1 = 0f, p2 = 0f, p3 = 0f, p4 = 0f)

/** The elements that fly in from the place where another element showed their name (LLP 1013.000). */
open class SharedOwner : ElementActionOwner() {
    internal val shared = SharedElements()
}

/** An element as the window shows it, in dp. */
private class Look(val x: Float, val y: Float, val width: Float, val height: Float, val radii: FloatArray, val background: Int) {
    /** The same element on a page that the preview of Back has scaled and moved. */
    fun on(page: FloatArray): Look {
        val (scale, dx, dy) = page
        return Look(x * scale + dx, y * scale + dy, width * scale, height * scale, FloatArray(4) { radii[it] * scale }, background)
    }
}

private class Holder(val id: Int, val generation: Int)

/** Where a flight began, in the coordinates of the parent of the element that flies. */
private class Flight(val x: Float, val y: Float, val from: Look)

internal class SharedElements {
    private val names = HashMap<Int, String>()
    private val leaving = HashMap<String, Look>()
    private val flights = HashMap<Int, Flight>()
    private val pictures = HashMap<String, WeakReference<Bitmap>>()

    /** The element that shows each name, or null while several do. */
    private var holders = HashMap<String, Holder?>()

    /** The canvas, whose preview of Back also moves the pages. */
    var view: ExactCanvasView? = null
        set(value) {
            layer?.let { (field?.parent as? ViewGroup)?.overlay?.remove(it) }
            layer = null
            field = value
        }
    private var layer: FlightLayer? = null

    /** The page that a Back gesture let go: its scale, and the offset that places it, in dp. */
    var held: FloatArray? = null

    val flying get() = flights.isNotEmpty()

    fun read(scene: SceneState, node: SceneNode, buf: ByteBuffer) {
        if (buf.get(buf.position()).toInt() != 0x26) {
            names.remove(node.id)
            return
        }
        buf.get()
        names[node.id] = scene.readUtf8(buf)
    }

    /** Remember how the elements look that a change removes or mounts anew. */
    fun leave(scene: SceneState, ids: IntArray) {
        for (id in ids) {
            val name = names.remove(id) ?: continue
            if (held == null) held = view?.heldPage()
            if (holders[name]?.id == id) look(scene, id)?.let { leaving[name] = held?.let(it::on) ?: it }
            flights.remove(id)
        }
    }

    /** After a change, let each name fly to the element that shows it now. */
    fun commit(scene: SceneState, whole: Boolean) {
        if (names.isEmpty() && holders.isEmpty()) return
        if (whole) names.keys.retainAll { scene.nodeById(it) != null }
        val before = holders
        val now = HashMap<String, Holder?>()
        for ((id, name) in names) {
            val node = scene.nodeById(id) ?: continue
            if (scene.isPresented(node)) now[name] = if (name in now) null else Holder(id, node.generation)
        }
        holders = now
        // Read each start first, while the flights that end here still show how their element looks.
        val starts = ArrayList<Pair<Int, Look>>()
        if (!whole && !(MOTION_TRANSACTION && scene.still) && (held != null || view?.predictiveBack?.let { it.isActive && !it.sliding } != true)) {
            for ((name, holder) in now) {
                val old = before[name] ?: continue
                if (holder == null || holder.id == old.id && holder.generation == old.generation) continue
                starts.add(holder.id to (leaving[name] ?: look(scene, old.id) ?: continue))
            }
        }
        prune(scene)
        for ((id, from) in starts) fly(scene, checkNotNull(scene.nodeById(id)), from)
        leaving.clear()
        pictures.keys.retainAll(names.values.toSet())
    }

    /** Once the boxes have begun to move, forget the flights that had nothing to animate. */
    fun settle(scene: SceneState) {
        prune(scene)
        if (flying && (held != null || view?.predictiveBack?.sliding == true)) view?.letGoOfPage()
        held = null
    }

    /** Forget the flights that have ended or whose element no longer shows its name. */
    fun prune(scene: SceneState) {
        if (!flying) return
        flights.keys.retainAll { id ->
            holders[names[id].orEmpty()]?.id == id && scene.nodeById(id)?.animatingLayout == true
        }
    }

    private fun fly(scene: SceneState, node: SceneNode, from: Look) {
        val to = look(scene, node.id) ?: return
        if (!scene.isCanvasOnly(node)) return
        val start = if (node.kind == KIND_TEXT && scene.layoutMotion.hasTransition(node.id)) node.leadingAt(from) else from
        val flight = Flight(node.shownX + start.x - to.x, node.shownY + start.y - to.y, start)
        flights[node.id] = flight
        if (layer == null) layer = view?.let { raise(scene, it) }
        scene.layoutMotion.fly(node, flight.x, flight.y, start.width, start.height, EASE)
    }

    /** End every flight at once. */
    fun land(scene: SceneState) {
        for (id in flights.keys) scene.layoutMotion.land(id)
        flights.clear()
    }

    /** A flying element is drawn above the page, so its own place stays empty. */
    fun hides(node: SceneNode) = flying && node.animatingLayout && node.id in flights

    /**
     * The element's picture. Until that is decoded, the picture that its name showed last. On the way to a smaller
     * box, the larger one, which stays sharp.
     */
    fun picture(node: SceneNode, ready: Bitmap?): Bitmap? {
        val name = names[node.id] ?: return ready
        val last = pictures[name]?.get()
        if (ready == null || last != null && last.width > ready.width && hides(node)) return last
        if (last !== ready) pictures[name] = WeakReference(ready)
        return ready
    }

    /** Draw the flying elements with the canvas, or above its page once they have a layer there. */
    fun paint(scene: SceneState, canvas: Canvas, view: ExactCanvasView) {
        val layer = layer
        if (layer == null) view.drawFlights(scene, canvas) else if (canvas.isHardwareAccelerated) layer.record()
    }

    /**
     * Draw the flying elements. Each keeps the width of its layout and is scaled to the box it has now, so what it
     * holds grows with it. Its height, corners and background change on the way.
     */
    fun draw(scene: SceneState, canvas: Canvas, density: Float, body: (SceneNode, Float, Float) -> Unit) {
        for ((id, flight) in flights) {
            val node = scene.nodeById(id) ?: continue
            val box = node.layoutSample ?: continue
            if (node.width <= 0f || node.shownWidth <= 0f) continue
            val at = scene.origin(node)
            val radii = floatArrayOf(node.radiusTL, node.radiusTR, node.radiusBR, node.radiusBL)
            val background = node.bgColor
            val (width, height) = box[2] to box[3]
            val shown = flight.look(node)
            val scale = node.shownWidth / node.width
            canvas.save()
            canvas.translate(at[0] * density, at[1] * density)
            canvas.scale(scale, scale)
            try {
                box[2] = node.width.toDouble()
                box[3] = height / scale
                node.wear(FloatArray(4) { shown.radii[it] / scale }, shown.background)
                body(node, node.width * density, (box[3] * density).toFloat())
            } finally {
                box[2] = width
                box[3] = height
                node.wear(radii, background)
                canvas.restore()
            }
        }
    }

    fun clear() {
        names.clear()
        holders.clear()
        leaving.clear()
        flights.clear()
        pictures.clear()
    }

    /** The element as it shows, or null while it is out of view. */
    private fun look(scene: SceneState, id: Int): Look? {
        val node = scene.nodeById(id) ?: return null
        val (x, y) = scene.origin(node)
        if (!scene.isInView(node, x, y)) return null
        flights[id]?.let { if (node.animatingLayout) return it.look(node, x, y) }
        return Look(x, y, node.shownWidth, node.shownHeight, node.radii(), node.bgColor)
    }
}

private fun ExactCanvasView.drawFlights(scene: SceneState, canvas: Canvas) =
    scene.shared.draw(scene, canvas, primitives.density) { node, width, height ->
        drawNodeBody(canvas, node, width, height, childrenCanCache = false, childCacheDepth = 1)
    }

/** Draws the flying elements over the fields of the page, which are views above the canvas. */
private class FlightLayer(private val scene: SceneState, private val canvasView: ExactCanvasView) : Drawable() {
    /** What the canvas drew last. A new recording shows without another drawing of the page. */
    private val picture = RenderNode("flights")

    fun record() {
        picture.setPosition(0, 0, canvasView.width, canvasView.height)
        val canvas = picture.beginRecording()
        try {
            canvasView.drawFlights(scene, canvas)
        } finally {
            picture.endRecording()
        }
    }

    override fun draw(canvas: Canvas) {
        canvas.save()
        canvas.translate(canvasView.x, canvasView.y)
        if (canvas.isHardwareAccelerated) canvas.drawRenderNode(picture) else canvasView.drawFlights(scene, canvas)
        canvas.restore()
    }

    override fun setAlpha(alpha: Int) {}
    override fun setColorFilter(filter: ColorFilter?) {}
    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
}

private fun raise(scene: SceneState, canvasView: ExactCanvasView): FlightLayer? {
    val page = canvasView.parent as? ViewGroup ?: return null
    return FlightLayer(scene, canvasView).also {
        page.overlay.add(it)
        page.invalidate()
    }
}

private fun SceneNode.radii() = floatArrayOf(radiusTL, radiusTR, radiusBR, radiusBL)

/** The element as it is laid out, with the middle of its leading edge where the other one had it. */
private fun SceneNode.leadingAt(other: Look): Look {
    val left = if (flags and FLAG_LAYOUT_RTL != 0) other.x + other.width - width else other.x
    return Look(left, other.y + (other.height - height) / 2, width, height, radii(), bgColor)
}

private fun SceneNode.wear(radii: FloatArray, background: Int) {
    radiusTL = radii[0]
    radiusTR = radii[1]
    radiusBR = radii[2]
    radiusBL = radii[3]
    bgColor = background
}

/** The look on the way, as far along as the side of the box that has the longest way. */
private fun Flight.look(node: SceneNode, x: Float = 0f, y: Float = 0f): Look {
    val start = floatArrayOf(this.x, this.y, from.width, from.height)
    val end = floatArrayOf(node.x, node.y, node.width, node.height)
    val shown = floatArrayOf(node.shownX, node.shownY, node.shownWidth, node.shownHeight)
    val side = (0..3).maxBy { abs(end[it] - start[it]) }
    val way = end[side] - start[side]
    val part = if (way == 0f) 1f else ((shown[side] - start[side]) / way).coerceIn(0f, 1f)
    val radii = node.radii()
    for (i in 0..3) radii[i] = from.radii[i] + (radii[i] - from.radii[i]) * part
    return Look(x, y, shown[2], shown[3], radii, mix(from.background, node.bgColor, part))
}

/** Mix two colours as CSS does, weighed by their alpha. */
private fun mix(from: Int, to: Int, part: Float): Int {
    if (from == to) return to
    val a = (from ushr 24) * (1 - part)
    val b = (to ushr 24) * part
    if (a + b < 0.5f) return 0
    fun channel(shift: Int) =
        Math.round(((from ushr shift and 255) * a + (to ushr shift and 255) * b) / (a + b)) shl shift
    return (Math.round(a + b) shl 24) or channel(16) or channel(8) or channel(0)
}

/** Whether the element belongs to a page in view. A dialog has a window of its own. */
private fun SceneState.isPresented(node: SceneNode) = !anyAbove(node) { it.isCovered || it.isDialogRoot }

/** Whether the canvas draws all of the element. A field or a video is a view of its own. */
private fun SceneState.isCanvasOnly(node: SceneNode): Boolean = when (node.kind) {
    KIND_FIELD, KIND_VIDEO, KIND_FRAME, KIND_NATIVE_VIEW -> false
    else -> !(NATIVE_CONTROLS && node.nativeControl) && node.children.all { id -> nodeById(id)?.let(::isCanvasOnly) != false }
}
