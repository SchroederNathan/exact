package exact.android

import exact.android.images.*
import kotlin.math.ceil

internal fun ExactActivity.syncSceneImages(images: ImageStore, window: WindowSample, dialogs: ExactDialogHost?) {
    val display = resources.displayMetrics
    syncSceneImageDemands(
        scene, images, display.density,
        vpW = if (window.width > 0f) window.width else display.widthPixels / display.density,
        vpH = if (window.height > 0f) window.height else display.heightPixels / display.density,
        // Only the canvas that draws a box knows when its keyframes end.
        showsClear = { (scene.ownCanvasOf(it, dialogs) ?: canvasView).gestures.showsClear(it) },
        isDialogOpen = { dialogs?.isDialogOpen(it) == true || NATIVE_SLOTS && scene.isSlotted(it) },
    )
}

/** Marks the nodes whose images became ready, and returns whether there are any. */
internal fun SceneState.takeReadyImages(images: ImageStore, urls: ArrayList<String>): Boolean {
    urls.clear()
    images.drainReadyUrls(urls)
    var anyDirty = false
    for (i in 0 until urls.size) {
        val ids = imageNodesByUrl[urls[i]] ?: continue
        for (id in ids) {
            nodeById(id)?.let { n ->
                n.cachedShader = null
                n.cachedShaderBmp = null
                if (IMAGE_FADES && n.imageUrl == urls[i]) pictureArrived(n)
            }
            markEnclosingRowDirty(id)
            anyDirty = true
        }
    }
    if (UNIFORM && anyDirty) uniform.pictureArrived()
    return anyDirty
}

/** How many screens away a picture is decoded before it is shown. The fastest fling needs a fifth of a second for them. */
private const val NEAR = 2f

private class PictureBox(
    val spec: ImageDemandSpec,
    /** Where it is in the window while nothing is scrolled. */
    val x: Float,
    val y: Float,
    val node: SceneNode,
    /** The innermost scroller that it is in, or 0. */
    val within: Int,
    val boundW: Float,
    val boundH: Float,
    /** Whether something else can move it. */
    val moves: Boolean,
)

/** The boxes of a revision's pictures. A scroll changes no more than how far they are from the screen. */
internal class PictureBoxes(
    private val revision: Long,
    val density: Float,
    val vpW: Float,
    val vpH: Float,
) {
    val specs = ArrayList<ImageDemandSpec>()
    /** Whether it has every picture that the revision can show. */
    var isWhole = true
    /** Whether the keyboard rests. Its motion gives the pictures other sizes. */
    var rests = true
    private val boxes = ArrayList<PictureBox>()

    fun isOf(scene: SceneState, density: Float, vpW: Float, vpH: Float) =
        revision == scene.revision && density == this.density && vpW == this.vpW && vpH == this.vpH

    fun add(spec: ImageDemandSpec, x: Float, y: Float, node: SceneNode, within: Int, boundW: Float, boundH: Float, moves: Boolean) {
        boxes.add(PictureBox(spec, x, y, node, within, boundW, boundH, moves))
    }

    /** Says of each picture how far its nearest box is. */
    fun look(scene: SceneState) {
        for (spec in specs) {
            spec.away = Float.POSITIVE_INFINITY
            spec.isNear = false
        }
        var within = 0
        var scrolledX = 0f
        var scrolledY = 0f
        for (box in boxes) {
            if (box.within != within) {
                within = box.within
                scrolledX = 0f
                scrolledY = 0f
                var at = scene.nodeById(within)
                while (at != null) {
                    if (at.isScrollable) {
                        scrolledX += scene.shownScrollX(at)
                        scrolledY += scene.shownScrollY(at)
                    }
                    at = if (at.isDialogRoot) null else scene.nodeById(at.parentId)
                }
            }
            val across = maxOf(scrolledX - box.x - box.node.width, box.x - scrolledX - box.boundW)
            val down = maxOf(scrolledY - box.y - box.node.height, box.y - scrolledY - box.boundH)
            val spec = box.spec
            spec.away = minOf(spec.away, maxOf(across - 40f, down - 40f, 0f))
            if (box.moves || across <= NEAR * box.boundW && down <= NEAR * box.boundH) spec.isNear = true
        }
        for (spec in specs) spec.priority = if (spec.away == 0f) HTTP_PRIORITY_HIGH else HTTP_PRIORITY_NORMAL
    }
}

/** Whether it can show its content elsewhere than the layout and the scrollers say. */
private fun SceneState.moves(node: SceneNode): Boolean {
    if (node.zooms || node.gestureSpec.isNotEmpty() || node.gestureStyleMask != 0 || transforms.hasTransform(node.id)) return true
    val motion = node.motion ?: return false
    return motion.observesTranslate || motion.observesRotate || motion.tx != 0f || motion.ty != 0f ||
        motion.scale != 1f || motion.scaleY != 1f || node.hasKeyframes || LIST_TRANSITIONS && motion.list != null
}

/**
 * Computes live image demand specs from [SceneState], assigning HIGH priority to nodes intersecting
 * the visible viewport (plus 40 dp edge margin) and NORMAL priority to mounted lookahead rows
 * (`LLP 1240.003` D2/S3). The store decodes those within [NEAR] screens that it has room for, the
 * nearest first. Skips covered and closed/hidden dialog subtrees.
 */
internal fun syncSceneImageDemands(
    scene: SceneState,
    images: ImageStore,
    density: Float,
    vpW: Float,
    vpH: Float,
    showsClear: (SceneNode) -> Boolean = { false },
    isDialogOpen: (Int) -> Boolean = { false },
) {
    if (IMAGE_EVENTS && scene.revision == 0L) return
    // Within a quarter of the window a scroll hardly changes which pictures are the nearest.
    val scrolled = scene.scrollableIds.fold(0f) { sum, id ->
        scene.nodeById(id)?.let { sum + scene.shownScrollX(it) + scene.shownScrollY(it) } ?: sum
    } / (vpH / 4f)
    if (images.hasAll(scene.revision, scrolled)) return
    images.boxes?.let { boxes ->
        if (boxes.isOf(scene, density, vpW, vpH)) {
            boxes.look(scene)
            return images.follow(boxes.specs, scene.revision, scrolled)
        }
    }
    images.boxes = null
    if (scene.imageNodesByUrl.isEmpty()) {
        images.syncSceneNodes(emptyList(), -1L, scrolled)
        return
    }
    val boxes = PictureBoxes(scene.revision, density, vpW, vpH)
    boxes.collect(scene, showsClear, isDialogOpen)
    boxes.look(scene)
    val isKnown = images.syncSceneNodes(boxes.specs, if (boxes.isWhole) scene.revision else -1L, scrolled)
    if (boxes.isWhole && boxes.rests && isKnown) images.boxes = boxes
}

/** Finds the boxes of the pictures that the scene can show now. */
internal fun PictureBoxes.collect(scene: SceneState, showsClear: (SceneNode) -> Boolean, isDialogOpen: (Int) -> Boolean) {
    for ((url, ids) in scene.imageNodesByUrl) {
        if (url.isEmpty() || (!IMAGE_EVENTS && url.startsWith("exact-vec:"))) continue
        for (id in ids) {
            val n = scene.nodeById(id) ?: continue
            if (n.isCovered) continue
            if (n.isDialogRoot && !isDialogOpen(id)) {
                isWhole = false
                continue
            }
            val standIn = IMAGE_FADES && scene.standsIn(n, url)
            val measure = IMAGE_SIZES && !standIn && n.flags and FLAG_IMAGE_SIZE != 0 && n.kind == KIND_IMAGE
            // A run of a paragraph has no box of its own.
            val icon = if (INLINE_ATOMS) n.atomPicture(url, density) else 0
            if (!IMAGE_EVENTS && !measure && icon == 0 && (n.width <= 0f || n.height <= 0f)) continue
            var absX = if (n.isDialogRoot) 0f else n.x + (scene.columnOf(id)?.colX ?: 0f)
            var absY = if (n.isDialogRoot) 0f else n.y
            var hidden = false
            var moves = scene.moves(n)
            var openDialogId = if (n.isDialogRoot && isDialogOpen(id)) id else 0
            var pid = if (n.isDialogRoot) 0 else n.parentId
            var within = 0
            var depth = 0
            while (pid != 0 && depth < MAX_SCENE_DEPTH) {
                val p = scene.nodeById(pid)
                // A load handler can reveal a parent whose opacity starts at zero.
                if (p == null || p.isCovered) {
                    hidden = true
                    break
                }
                if (!IMAGE_EVENTS && p.opacity <= 0f && !showsClear(p)) {
                    isWhole = false
                    hidden = true
                    break
                }
                if (p.isDialogRoot) {
                    if (!isDialogOpen(pid)) {
                        isWhole = false
                        hidden = true
                        break
                    }
                    if (p.isScrollable && within == 0) within = pid
                    openDialogId = pid
                    break
                }
                moves = moves || scene.moves(p)
                if (p.isScrollable && within == 0) within = pid
                absX += p.x + (scene.columnOf(pid)?.colX ?: 0f)
                absY += p.y
                pid = p.parentId
                depth++
            }
            if (hidden) continue
            val boundW: Float
            val boundH: Float
            if (openDialogId != 0) {
                val dlg = scene.nodeById(openDialogId)
                boundW = if (dlg != null && dlg.width > 0f) minOf(dlg.width, vpW) else vpW
                boundH = if (dlg != null && dlg.height > 0f) minOf(dlg.height, vpH) else vpH
            } else {
                boundW = vpW
                boundH = vpH
            }
            val keyed = scene.keyboardMotion.imageWidth(n)
            if (keyed != null) rests = false
            var spec = ImageDemandSpec(
                url = url,
                widthPx = if (INLINE_ATOMS && icon > 0) icon else ceil((keyed ?: n.width) * density).toInt(),
                heightPx = if (INLINE_ATOMS && icon > 0) icon else ceil((scene.keyboardMotion.imageHeight(n) ?: n.height) * density).toInt(),
                fit = if (INLINE_ATOMS && icon > 0) FIT_CONTAIN else if (IMAGE_BLUR) scene.imageFit(n, density) else n.objectFit,
                priority = HTTP_PRIORITY_NORMAL,
            )
            // Uses of one URL are adjacent. Only measurements and events need each node.
            if (!IMAGE_EVENTS && !IMAGE_SIZES && ids.size > 1 && spec == specs.lastOrNull()) spec = specs.last() else specs.add(spec)
            add(spec, absX, absY, n, within, boundW, boundH, moves)
            if (IMAGE_EVENTS && icon == 0 && !standIn) spec.captureImageNode(id)
            if (IMAGE_SIZES && measure) spec.measureId = id
        }
    }
}
