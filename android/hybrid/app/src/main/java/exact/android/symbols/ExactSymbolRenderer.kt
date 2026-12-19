package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.util.LruCache

/**
 * Instance-scoped HWUI vector symbol cache and renderer for `exact-vec:` payloads
 * produced from `SymbolSet::Material` and `app.forma` icon SVGs (P12, LLP 1224.000 D2).
 */
internal class ExactSymbolRenderer {
    private class ParsedSymbol(
        val vbX: Float,
        val vbY: Float,
        val vbW: Float,
        val vbH: Float,
        val filled: Boolean,
        val path: Path,
    )

    // Reuse antialiased CPU coverage for small, stationary filled symbols. Cache by
    // both physical dimensions and final color, including alpha. Evicted bitmaps can
    // still belong to a RenderNode display list and must not be recycled here.
    private data class RasterKey(val spec: String, val width: Int, val height: Int, val color: Int)
    private val rasters = object : LruCache<RasterKey, Bitmap>(1024 * 1024) {
        override fun sizeOf(key: RasterKey, value: Bitmap): Int = value.byteCount
    }
    private val cache = HashMap<String, ParsedSymbol?>(32)
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }

    fun draw(
        canvas: Canvas, spec: String, tintColor: Int, wPx: Float, hPx: Float,
        pixelAligned: Boolean = false,
    ): Boolean {
        if (!spec.startsWith(PREFIX) || wPx <= 0f || hPx <= 0f) return false
        val sym = cache.getOrPut(spec) { parse(spec) } ?: return false
        val scale = minOf(wPx / sym.vbW, hPx / sym.vbH)
        if (scale <= 0f || !scale.isFinite()) return false
        val dx = (wPx - sym.vbW * scale) * 0.5f
        val dy = (hPx - sym.vbH * scale) * 0.5f

        if ((tintColor ushr 24) == 0) return true
        paint.color = tintColor
        if (sym.filled) {
            paint.style = Paint.Style.FILL
        } else {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 2f
        }

        if (pixelAligned && sym.filled && canvas.isHardwareAccelerated &&
            wPx in 1f..MAX_RASTER_PX && hPx in 1f..MAX_RASTER_PX &&
            wPx == wPx.toInt().toFloat() && hPx == hPx.toInt().toFloat()
        ) {
            val key = RasterKey(spec, wPx.toInt(), hPx.toInt(), tintColor)
            val raster = rasters.get(key) ?: Bitmap.createBitmap(
                key.width, key.height, Bitmap.Config.ARGB_8888,
            ).also { bmp ->
                bmp.density = Bitmap.DENSITY_NONE
                drawPath(Canvas(bmp), sym, scale, dx, dy)
                rasters.put(key, bmp)
            }
            canvas.drawBitmap(raster, 0f, 0f, null)
        } else {
            drawPath(canvas, sym, scale, dx, dy)
        }
        return true
    }

    private fun drawPath(canvas: Canvas, sym: ParsedSymbol, scale: Float, dx: Float, dy: Float) {
        val saved = canvas.save()
        canvas.translate(dx, dy)
        canvas.scale(scale, scale)
        canvas.translate(-sym.vbX, -sym.vbY)
        canvas.drawPath(sym.path, paint)
        canvas.restoreToCount(saved)
    }

    fun clear() {
        rasters.evictAll()
        cache.clear()
    }

    private fun parse(spec: String): ParsedSymbol? {
        val body = spec.substring(PREFIX.length)
        val colon = body.indexOf(':')
        if (colon <= 0) return null
        val header = body.substring(0, colon).split(',')
        if (header.size != 5) return null
        val vbX = header[0].toFloatOrNull() ?: return null
        val vbY = header[1].toFloatOrNull() ?: return null
        val vbW = header[2].toFloatOrNull() ?: return null
        val vbH = header[3].toFloatOrNull() ?: return null
        val flags = header[4].toIntOrNull() ?: return null
        if (vbW <= 0f || vbH <= 0f) return null

        val filled = (flags and 1) != 0
        val evenOdd = (flags and 2) != 0
        val path = Path().apply {
            fillType = if (evenOdd) Path.FillType.EVEN_ODD else Path.FillType.WINDING
        }
        val cmds = body.substring(colon + 1)
        var start = 0
        val len = cmds.length
        while (start < len) {
            var end = cmds.indexOf(';', start)
            if (end < 0) end = len
            if (end > start) {
                when (cmds[start]) {
                    'M' -> {
                        val nums = cmds.substring(start + 1, end).split(',')
                        if (nums.size == 2) {
                            val x = nums[0].toFloatOrNull() ?: return null
                            val y = nums[1].toFloatOrNull() ?: return null
                            path.moveTo(x, y)
                        }
                    }
                    'L' -> {
                        val nums = cmds.substring(start + 1, end).split(',')
                        if (nums.size == 2) {
                            val x = nums[0].toFloatOrNull() ?: return null
                            val y = nums[1].toFloatOrNull() ?: return null
                            path.lineTo(x, y)
                        }
                    }
                    'C' -> {
                        val nums = cmds.substring(start + 1, end).split(',')
                        if (nums.size == 6) {
                            val x1 = nums[0].toFloatOrNull() ?: return null
                            val y1 = nums[1].toFloatOrNull() ?: return null
                            val x2 = nums[2].toFloatOrNull() ?: return null
                            val y2 = nums[3].toFloatOrNull() ?: return null
                            val x = nums[4].toFloatOrNull() ?: return null
                            val y = nums[5].toFloatOrNull() ?: return null
                            path.cubicTo(x1, y1, x2, y2, x, y)
                        }
                    }
                    'Z' -> path.close()
                }
            }
            start = end + 1
        }
        return ParsedSymbol(vbX, vbY, vbW, vbH, filled, path)
    }

    companion object {
        // Same small-icon cutoff as the painted Android player.
        private const val MAX_RASTER_PX = 160f
        private const val PREFIX = "exact-vec:"
    }
}
