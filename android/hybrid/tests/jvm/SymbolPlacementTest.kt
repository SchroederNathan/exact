package exact.android

import android.graphics.RectF
import exact.android.images.averagePng
import exact.android.images.canAverageCover
import exact.android.images.preferredPngTarget

private fun testPngAverages() {
    val limit = 12 * 1024 * 1024
    requireHybridTrue(canAverageCover(402, 874, 118, 256, limit)) { "small PNG cover" }
    requireHybridTrue(canAverageCover(874, 402, 279, 128, limit)) { "landscape cover at 3x" }
    requireHybridTrue(canAverageCover(256, 1024, 128, 512, limit)) { "largest portrait area" }
    requireHybridTrue(!canAverageCover(258, 1024, 129, 512, limit)) { "output pixel limit" }
    requireHybridTrue(!canAverageCover(128, 1026, 64, 513, limit)) { "long strip" }
    requireHybridTrue(!canAverageCover(402, 874, Int.MAX_VALUE, 128, limit)) { "oversized target" }
    requireHybridTrue(!canAverageCover(402, 874, 118, 256, 402 * 874 * 32 - 1)) { "decode worker budget" }
    requireHybridTrue(!canAverageCover(1024, 1024, 128, 128, Int.MAX_VALUE)) { "large sources stay sampled" }
    requireHybridTrue(!canAverageCover(320, 320, 224, 224, limit)) { "near-native scale" }
    requireHybridTrue(!canAverageCover(128, 128, 32, 32, limit)) { "tiny icon" }
    requireHybridTrue(!canAverageCover(Int.MAX_VALUE, Int.MAX_VALUE, 96, 96, limit)) { "oversized dimensions" }

    val red = 0xffff0000.toInt()
    val green = 0xff00ff00.toInt()
    val blue = 0xff0000ff.toInt()
    val row = intArrayOf(red, green, blue)
    val expected = listOf(0xffaa5500.toInt(), 0xff0055aa.toInt())
    val across = averagePng(3, 2, 2, 1) { _, pixels -> row.copyInto(pixels) }
    val down = averagePng(2, 3, 1, 2) { y, pixels -> pixels.fill(row[y]) }
    requireHybridEquals(expected, across.toList(), "horizontal pixel overlap")
    requireHybridEquals(expected, down.toList(), "vertical pixel overlap")
    val transparent = averagePng(2, 2, 1, 1) { y, pixels -> pixels.fill(if (y == 0) red else 0xff) }
    requireHybridEquals(0x80ff0000.toInt(), transparent.single(), "transparent colors contribute no ink")
    var reads = 0
    val white = averagePng(402, 874, 118, 256) { y, pixels ->
        requireHybridEquals(reads++, y, "read source rows once in order")
        pixels.fill(-1)
    }
    requireHybridEquals(874, reads, "complete source")
    requireHybridTrue(white.size == 118 * 256 && white.all { it == -1 }) { "opaque channel sums do not overflow" }
}

private fun testPngTargets() {
    val limit = 12 * 1024 * 1024
    val thumbnail = 236 * 512 * 4
    fun target(w: Int, h: Int, x: Int, y: Int, bytes: Int = limit, fit: Int = FIT_CONTAIN) =
        preferredPngTarget(w, h, x, y, bytes, fit)
    requireHybridEquals(236 to 512, target(402, 874, 224, 488, thumbnail), "round on the long side")
    requireHybridEquals(512 to 236, target(874, 402, 488, 224), "landscape")
    requireHybridEquals(402 to 874, target(402, 874, 398, 864), "preserve near-natural image")
    requireHybridEquals(null, target(402, 874, 236, 512), "already aligned")
    requireHybridEquals(null, target(402, 874, 224, 488, thumbnail - 1), "respect byte ceiling")
    requireHybridEquals(null, target(1024, 1024, 32, 32), "tiny thumbnails stay small")
    val coverBytes = 118 * 256 * 4
    requireHybridEquals(118 to 256, target(402, 874, 96, 209, coverBytes, FIT_COVER), "portrait cover")
    requireHybridEquals(256 to 118, target(874, 402, 209, 96, fit = FIT_COVER), "landscape cover")
    requireHybridEquals(null, target(402, 874, 96, 209, coverBytes - 1, FIT_COVER), "cover byte limit")
    requireHybridEquals(null, target(402, 874, 96, 209), "contain keeps its smaller decode")
    requireHybridEquals(null, target(1024, 1024, 96, 96, fit = FIT_COVER), "excess growth")
    requireHybridEquals(null, target(80, 900, 20, 220, fit = FIT_COVER), "narrow strip")
    requireHybridEquals(null, target(1024, 1024, 224, 224, fit = FIT_COVER), "larger surface")
    requireHybridEquals(104 to 226, target(104, 226, 96, 209, fit = FIT_COVER), "clip to natural size")
    val huge = Int.MAX_VALUE
    requireHybridEquals(null, target(huge, huge, huge - 1, huge - 1), "avoid integer overflow")
}

private fun testNaturalImagePlacement() {
    testPngTargets()
    testPngAverages()
    fun fitted(mode: Int, w: Float, h: Float): List<Float> {
        val rect = RectF(0f, 0f, 3f, 8f)
        fitBitmap(rect, mode, w, h)
        return listOf(rect.left, rect.top, rect.right, rect.bottom)
    }
    requireHybridEquals(listOf(0.25f, 0f, 1.75f, 4f), fitted(FIT_CONTAIN, 2f, 4f), "natural aspect")
    requireHybridEquals(listOf(0f, -2f, 3f, 6f), fitted(FIT_COVER, 3f, 4f), "center crop")
    requireHybridEquals(listOf(0f, 0f, 3f, 4f), fitted(FIT_FILL, 3f, 4f), "fill stretches both axes")
    requireHybridEquals(listOf(-1f, -2f, 2f, 6f), fitted(FIT_NONE, 1f, 4f), "original size")
    requireHybridEquals(listOf(1f, 2f, 4f, 10f), fitted(FIT_SCALE_DOWN, 5f, 12f), "no upscale")
    requireHybridEquals(listOf(0.25f, 0f, 1.75f, 4f), fitted(FIT_SCALE_DOWN, 2f, 4f), "downsample")
}

internal fun testSymbolPixelEdges() {
    testNaturalImagePlacement()
    testRoundedBoxEdges()
    requireHybridEquals(11f, devicePixel(3.9999998f * 2.625f), "drift at a positive half-pixel")
    requireHybridEquals(-10f, devicePixel(-4f * 2.625f), "negative half rounds upward")
    for (density in floatArrayOf(1f, 1.5f, 2f, 2.625f, 3f, 3.5f)) {
        for (i in -64..64) {
            val origin = i / 64f
            val size = 16f * density
            val extent = devicePixel(origin + size) - devicePixel(origin)
            requireHybridEquals(size, extent, "integral extent is independent of origin")
            requireHybridEquals(devicePixel(origin) + 1f, devicePixel(origin + 1f), "whole scroll")
        }
    }
    requireHybridEquals(1f, devicePixel(0.25f + 0.25f), "accumulate offsets before rounding")
    requireHybridEquals(-1f, devicePixel(-0.5078125f), "quantize negative ties away from zero")
    requireHybridEquals(-0.25f, symbolShift(0.25f, 42f), "integral glyph origin")
    requireHybridEquals(0.125f, symbolShift(0f, 36.75f), "fractional glyph keeps scale")
    testLayerOrigins()
    val density = 2.625f
    val top = 111.8125f * density
    val bottom = 830.28125f * density
    requireHybridEquals(294f, bitmapPixel(top, density), "rounded leading edge")
    requireHybridEquals(2180f, bitmapPixel(bottom, density), "half pixel after dp quantization")
    requireHybridEquals(2179f, bitmapPixel(bottom - density / 64f, density), "one unit below tie")
    for (d in floatArrayOf(1f, 1.5f, 2f, 2.625f, 3f, 3.5f)) {
        for (i in -64..64) {
            val p = i * d / 64f
            val middle = bitmapPixel(p + 10.5f, d)
            val first = middle - bitmapPixel(p, d)
            val last = bitmapPixel(p + 21f, d) - middle
            requireHybridEquals(21f, first + last, "adjacent bitmaps share a boundary")
        }
    }
}

private fun testLayerOrigins() {
    val parent = SceneNode(40)
    val child = SceneNode(41)
    var draws = 0
    fun record(x: Float, y: Float) {
        parent.recordLayer(x, y, 900f, 520f) { _, px, py ->
            draws++
            requireHybridEquals(x - kotlin.math.floor(x), px, "fractional parent offset")
            requireHybridEquals(y - kotlin.math.floor(y), py, "fractional parent offset")
        }
    }
    record(44.625f, 60.25f)
    record(45.625f, -9.75f)
    requireHybridEquals(1, draws, "whole-pixel scroll reuses the recording")
    record(45.375f, -9.75f)
    record(45.375f, -9.25f)
    requireHybridEquals(3, draws, "phase changes invalidate equal-sized layers")
    parent.renderDirty = true
    record(45.375f, -9.25f)
    requireHybridEquals(4, draws, "dirty content still invalidates")

    var visits = 0
    val left = listOf(97f, 344f, 591f, 837f)
    val widths = listOf(221f, 220f, 220f, 221f)
    parent.recordLayer(44.625f, 0f, 1100f, 550f) { _, px, py ->
        for (i in left.indices) {
            val childX = px + (20f + 94f * i) * 2.625f
            child.recordLayer(childX, py, 220.5f, 504f) { _, cx, _ ->
                visits++
                val start = bitmapPixel(cx, 2.625f)
                val end = bitmapPixel(cx + 220.5f, 2.625f)
                requireHybridEquals(left[i], 44f + childX - cx + start, "nested origin")
                requireHybridEquals(widths[i], end - start, "rounded neighboring edges")
            }
        }
    }
    requireHybridEquals(4, visits, "all four child phases recorded")
    requireHybridEquals(0f, recordingPhase(Float.NaN, 16f), "unplaced preview")
    requireHybridEquals(0f, recordingPhase(0.5f, 4096f), "render target cap")
    requireHybridEquals(0.75f, recordingPhase(-0.25f, 12f), "negative document origin")
}

private fun testRoundedBoxEdges() {
    requireHybridEquals(-40_000_000f, devicePixel(-40_000_000f), "large translation")
    val node = SceneNode(1).apply {
        width = 16f
        height = 8f
        radiusTL = 4f
        radiusTR = 4f
        radiusBR = 4f
        radiusBL = 4f
        clipEnabled = true
        clipW = width
        clipH = height
    }
    val scratch = RectF()
    fun bounds(x: Float, y: Float) =
        alignedRoundedBox(node, scratch, x, y, node.width * 2.625f, node.height * 2.625f)
    for (i in -128..128) {
        val y = i / 64f
        val rect = checkNotNull(bounds(-10.5f, y))
        requireHybridEquals(0.5f, rect.left, "negative translated edge")
        requireHybridEquals(42f, rect.right - rect.left, "unscaled integral width")
        requireHybridEquals(devicePixel(y), y + rect.top, "clip origin on the recording surface")
        requireHybridEquals(21f, rect.bottom - rect.top, "integral rounded height")
    }
    node.clipEnabled = false
    fun width(x: Float, size: Float): Float {
        val rect = checkNotNull(alignedRoundedBox(node, scratch, x, 0f, size, 21f))
        return rect.right - rect.left
    }
    requireHybridEquals(10f, width(44.625f, 10.75f), "round adjacent edges together")
    requireHybridEquals(11f, width(44.375f, 10.75f), "phase changes fractional width")
    requireHybridEquals(1f, width(0f, 0.125f), "retain a thin fill")
    requireHybridEquals(0f, width(0f, 0.0625f), "subthreshold fill")
    requireHybridEquals(null, bounds(Float.NaN, 0f), "moving surface")
    requireHybridEquals(null, bounds(0f, Float.NaN), "preview")
    node.clipEnabled = true
    node.clipW -= 1f
    requireHybridEquals(null, bounds(0f, 0f), "inset clip")
    node.clipW = node.width
    node.borderTop = 1f
    requireHybridEquals(null, bounds(0f, 0f), "border")
    node.borderTop = 0f
    node.radiusTL = 1f
    requireHybridEquals(null, bounds(0f, 0f), "asymmetric radius")
    node.radiusTL = node.radiusTR
    node.flags = FLAG_SCROLLS
    requireHybridEquals(null, bounds(0f, 0f), "scroller")
    node.flags = 0
    node.kind = KIND_IMAGE
    requireHybridEquals(null, bounds(0f, 0f), "bitmap")
}
