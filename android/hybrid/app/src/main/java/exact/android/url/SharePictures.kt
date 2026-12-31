package exact.android

import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.util.Log
import java.io.File
import java.util.UUID
import kotlin.concurrent.thread
import kotlin.math.roundToInt

private class ShareCanvas(bitmap: Bitmap) : Canvas(bitmap) {
    var complete = true
}

internal val Canvas.isSharePicture get() = this is ShareCanvas

/** The canvas has already applied the ancestors' clips and the element's transform. */
@Suppress("DEPRECATION")
internal fun Canvas.missingShareContent(width: Float, height: Float) {
    if (this is ShareCanvas && !quickReject(0f, 0f, width, height, Canvas.EdgeType.AA)) complete = false
}

/** Draw this element at its own origin. No pixels from the page or its other views enter the bitmap. */
internal fun ExactCanvasView.sharePicture(node: SceneNode, remaining: Long): Bitmap {
    check(isCanvasTargetLive(scene, node.id, node.generation, renderRootOverride, released = true))
    val (x, y) = scene.origin(node)
    check(scene.isInView(node, x, y))
    // drawDialog places the dialog root at the origin of its own canvas.
    val root = if (renderRootOverride == 0) null else scene.origin(checkNotNull(scene.nodeById(renderRootOverride)))
    val left = x - (root?.get(0) ?: 0f)
    val top = y - (root?.get(1) ?: 0f)
    check(left * density < width && top * density < height && left + node.shownWidth > 0 && top + node.shownHeight > 0)
    check(!scene.anyAbove(node) { gestureTransform(it.id).drawnOpacity(it.opacity) <= 0f })
    val width = node.shownWidth * density
    val height = node.shownHeight * density
    val w = width.roundToInt()
    val h = height.roundToInt()
    check(w > 0 && h > 0 && w.toLong() * h <= remaining)
    val picture = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    try {
        val canvas = ShareCanvas(picture)
        withLooks {
            drawNodeBody(canvas, node, width, height, childrenCanCache = false, childCacheDepth = 1, suppressVideoPunch = true)
        }
        check(canvas.complete)
        return picture
    } catch (failure: Throwable) {
        picture.recycle()
        throw failure
    }
}

/** Use a private folder outside the three app:/ roots. No path comes from the request. */
private fun ExactActivity.savePictures(pictures: List<Bitmap>): List<File> {
    val folder = File(cacheDir, "exact-share")
    check(folder.mkdirs() || folder.isDirectory)
    val expired = System.currentTimeMillis() - 3_600_000L
    folder.listFiles()?.forEach { if (it.lastModified() < expired) it.delete() }
    val files = pictures.map { File(folder, "${UUID.randomUUID()}.png") }
    try {
        for ((i, file) in files.withIndex()) {
            file.outputStream().use { check(pictures[i].compress(Bitmap.CompressFormat.PNG, 100, it)) }
        }
        return files
    } catch (failure: Throwable) {
        files.forEach { it.delete() }
        throw failure
    }
}

/** A file of the app, sent after [at] pictures. */
private class SharedPath(val at: Int, val path: String)

/** What a share lends. A copied file has a folder of its own. */
private class Attachments {
    val pictures = ArrayList<File>()
    val files = ArrayList<File>()

    fun delete() {
        pictures.forEach { it.delete() }
        files.forEach { it.parentFile?.deleteRecursively() }
    }
}

/** The type of every attachment, or the widest one that they share. */
internal fun commonType(types: Set<String>): String =
    types.singleOrNull() ?: "${types.map { it.substringBefore('/') }.distinct().singleOrNull() ?: "*"}/*"

private fun ExactActivity.attach(bitmaps: List<Bitmap>, paths: List<SharedPath>, send: Intent): Attachments {
    val attached = Attachments()
    try {
        if (bitmaps.isNotEmpty()) attached.pictures.addAll(savePictures(bitmaps))
        var remaining = LENT_BYTES
        for (shared in paths) {
            val copy = copyToLend(shared.path, "", remaining)
            attached.files.add(copy)
            remaining -= copy.length()
        }
        val streams = ArrayList<Uri>()
        val types = LinkedHashSet<String>()
        var next = 0
        for (i in 0..bitmaps.size) {
            while (next < paths.size && paths[next].at == i) {
                val address = lentAddress(attached.files[next++])
                streams.add(address)
                types.add(checkNotNull(contentResolver.getType(address)))
            }
            attached.pictures.getOrNull(i)?.let {
                streams.add(Uri.parse("content://$packageName.exact-share/${it.name}"))
                types.add("image/png")
            }
        }
        send.type = commonType(types)
        if (streams.size == 1) {
            send.putExtra(Intent.EXTRA_STREAM, streams.first())
        } else {
            send.action = Intent.ACTION_SEND_MULTIPLE
            send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, streams)
        }
        val clip = ClipData("share", types.toTypedArray(), ClipData.Item(streams.first()))
        for (i in 1 until streams.size) clip.addItem(ClipData.Item(streams[i]))
        send.clipData = clip
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return attached
    } catch (failure: Throwable) {
        attached.delete()
        throw failure
    }
}

private fun refusedPicture() = Log.w("Exact", "Share refused. Choose visible elements that Android can draw together.")

private fun refusedFile() = Log.w(
    "Exact",
    "Share refused. Name finished files of at most 16 MiB in all under a folder of an `fs.read` grant in app.json.",
)

/** [header] has the revision and the pictures' nodes, then each file after a U+0001. */
internal fun ExactActivity.sharePictures(header: String, send: Intent, current: () -> Boolean) {
    val fields = header.split('\u0001')
    val paths = fields.subList(1, fields.size).map {
        SharedPath(it.substringBefore(' ').toInt(), it.substringAfter(' '))
    }
    val pictures = mutableListOf<Bitmap>()
    val drawn = runCatching {
        if (fields.first().isEmpty()) return@runCatching
        val ids = fields.first().split(',')
        check(ids.first().toLong() == scene.revision && ids.size in 2..17)
        // At most 32 MiB of ARGB pixels for the entire request.
        var remaining = 8L * 1024 * 1024
        for (i in 1 until ids.size) {
            val node = checkNotNull(scene.nodeById(ids[i].toInt()))
            val view = canvasOf(node)
            val root = (if (NATIVE_SLOTS) scene.slotOf(node.id)?.windowRoot() else null) ?: view.renderRootOverride
            check(view.isShown && dialogHost.isExposed(root))
            val bitmap = view.sharePicture(node, remaining)
            pictures.add(bitmap)
            remaining -= bitmap.width.toLong() * bitmap.height
        }
    }
    if (drawn.isFailure) {
        pictures.forEach(Bitmap::recycle)
        refusedPicture()
        return
    }
    preparing = true
    thread(name = "ExactShare") {
        val saved = runCatching { attach(pictures, paths, send) }
        pictures.forEach(Bitmap::recycle)
        postOwnerResult {
            if (current()) {
                if (saved.isSuccess) showShareSheet(send) else if (paths.isEmpty()) refusedPicture() else refusedFile()
            } else if (saved.isSuccess) {
                thread(name = "ExactShareCleanup") {
                    saved.getOrThrow().delete()
                    postOwnerResult { finishLaunch() }
                }
                return@postOwnerResult
            }
            finishLaunch()
        }
    }
}
