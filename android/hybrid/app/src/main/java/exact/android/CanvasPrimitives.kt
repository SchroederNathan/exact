package exact.android

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.RenderNode
import android.graphics.Shader
import android.text.Layout
import android.text.StaticLayout
import android.text.TextUtils
import exact.android.images.BITMAP_IMAGES
import exact.android.images.ImageStore
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

// Layout transmits 1/64 dp units. If the half pixel lies inside the
// transmitted unit, break the tie upward on both sides of the shared edge.
internal fun bitmapPixel(edge: Float, density: Float): Float {
    val half = kotlin.math.floor(edge) + 0.5f
    return if (abs(edge - half) < density / 128f) half + 0.5f else devicePixel(edge)
}

// A display list can move by whole pixels without changing its contents.
// Reserve the subpixel part of its origin inside the recording so nested
// children snap against the same edges as an uncached subtree.
internal fun recordingPhase(edge: Float, extent: Float): Float {
    if (!edge.isFinite()) return 0f
    val phase = edge - kotlin.math.floor(edge)
    return if (extent + phase <= ExactCanvasView.MAX_RENDER_NODE_PX) phase else 0f
}

internal inline fun SceneNode.recordLayer(
    x: Float, y: Float, w: Float, h: Float, draw: (Canvas, Float, Float) -> Unit,
): RenderNode {
    val layer = renderNode ?: RenderNode("node-$id").also { renderNode = it }
    // Keep a moving layer's texture stable. The outer canvas applies motion.
    val moving = animatingTranslation
    val px = if (moving) 0f else recordingPhase(x, w)
    val py = if (moving) 0f else recordingPhase(y, h)
    val rw = ceil(w + px).toInt().coerceAtLeast(1)
    val rh = ceil(h + py).toInt().coerceAtLeast(1)
    if (!renderDirty && layer.width == rw && layer.height == rh &&
        layer.translationX == -px && layer.translationY == -py && layer.hasDisplayList()
    ) return layer

    layer.setPosition(0, 0, rw, rh)
    // The inverse translation cancels the recording inset and is also the
    // cache key when the rounded dimensions stayed the same.
    layer.setTranslationX(-px)
    layer.setTranslationY(-py)
    val recording = layer.beginRecording(rw, rh)
    recording.translate(px, py)
    draw(recording, px, py)
    layer.endRecording()
    renderDirty = false
    return layer
}

// Quantize float noise at half pixels as in the painted Android host's device_pixel.
// Round edges in the recording surface, never the offsets of individual ancestors.
internal fun devicePixel(edge: Float): Float =
    // Float has no fractional bits from 2^23 on. Avoid saturating the intermediate Int.
    if (abs(edge) >= 8_388_608f) edge
    else (kotlin.math.sign(edge) * (abs(edge) * 64f).roundToInt() / 64f).roundToInt().toFloat()

// Align the box center to the rounded edges. Preserve the authored vector scale
// when a fractional extent would otherwise grow or shrink by a pixel.
internal fun symbolShift(origin: Float, extent: Float): Float =
    ((devicePixel(origin) - origin) + (devicePixel(origin + extent) - (origin + extent))) * 0.5f

private fun uniformRadius(n: SceneNode): Boolean =
    n.radiusTL == n.radiusTR && n.radiusTR == n.radiusBR && n.radiusBR == n.radiusBL

// Align both edges in the recording surface, keeping the result local to the node.
// Like the painted host's pixel_box, preserve tiny positive extents over 1/16 px.
private fun boxEnd(origin: Float, size: Float, start: Float): Float {
    val end = devicePixel(origin + size) - origin
    return if (end == start && size > 1f / 16f) start + 1f else end
}

internal fun alignedRoundedBox(
    node: SceneNode, target: RectF, x: Float, y: Float, width: Float, height: Float,
): RectF? {
    if (node.kind != KIND_BOX || node.isScrollable || !uniformRadius(node) ||
        node.radiusTL <= 0f || node.borderTop != 0f || node.borderRight != 0f ||
        node.borderBottom != 0f || node.borderLeft != 0f ||
        node.animatingLayout || node.animatingTranslation ||
        !x.isFinite() || !y.isFinite() || width <= 0f || height <= 0f ||
        !(x + width).isFinite() || !(y + height).isFinite()
    ) return null
    // An inset clip or a border needs its own concentric inner edge.
    if (node.clipEnabled && (node.clipX != 0f || node.clipY != 0f ||
            node.clipW != node.width || node.clipH != node.height)) return null
    val left = devicePixel(x) - x
    val top = devicePixel(y) - y
    target.set(left, top, boxEnd(x, width, left), boxEnd(y, height, top))
    return target
}

// Fit the original image. Independent rounding of the decoder's target
// dimensions can change the aspect ratio of the cached bitmap.
internal fun fitBitmap(rect: RectF, fit: Int, width: Float, height: Float) {
    val nw = rect.right
    val nh = rect.bottom
    val scale = when (fit) {
        FIT_COVER -> maxOf(width / nw, height / nh)
        FIT_CONTAIN -> minOf(width / nw, height / nh)
        FIT_NONE -> 1f
        FIT_SCALE_DOWN -> minOf(1f, width / nw, height / nh)
        else -> {
            rect.set(0f, 0f, width, height)
            return
        }
    }
    val dx = (width - nw * scale) * 0.5f
    val dy = (height - nh * scale) * 0.5f
    rect.set(dx, dy, width - dx, height - dy)
}

/**
 * Reusable HWUI drawing primitives and scratch buffers owned per [ExactCanvasView] instance:
 * fills, borders, video cutout shapes, rounded hardware `BitmapShader` images, and single-line /
 * `StaticLayout` Tier-1 text.
 */
internal class CanvasPrimitives(
    private val density: Float,
    val measurer: TextMeasurer,
    private val vectors: ExactVectorRenderer,
    private val themeState: ExactThemeState,
) : ShadowPainter() {
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val rectFillPaint = Paint().apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val bitmapPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val shaderPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private var lastTintColor: Int = 0
    private var lastTintFilter: PorterDuffColorFilter? = null
    private val shaderMatrix = Matrix()
    private val tmpRectF = RectF()
    // Consumed by the box fill and its overflow clip before drawing any child.
    val roundedBox = RectF()
    private val tmpSrcRect = Rect()
    private val tmpDstRect = RectF()
    private val tmpPath = Path()
    private val tmpRadii = FloatArray(8)

    fun isInvisibleLeaf(node: SceneNode, scene: SceneState): Boolean =
        node.kind == KIND_BOX &&
            node.children.isEmpty() &&
            node.bgColor == 0 &&
            (!CANVAS_SHADOWS || !node.hasShadows()) &&
            (!EXACT_GRADIENTS_ENABLED || !scene.gradients.hasGradient(node.id)) &&
            node.borderTop == 0f &&
            node.borderRight == 0f &&
            node.borderBottom == 0f &&
            node.borderLeft == 0f

    /**
     * The colour a press ripples in: the pressed node's content colour, the colour of the first
     * visible text or symbol inside it, as Material's ripple takes `LocalContentColor`. A child
     * with its own background is another surface and is not searched. Where the node holds no
     * text or symbol, the scheme's ink.
     */
    fun contentColour(scene: SceneState, node: SceneNode, fallbackInk: Int, depth: Int = 0): Int {
        if (node.kind == KIND_TEXT && node.text.isNotEmpty() && node.width > 0f && node.height > 0f) {
            if (!node.hasTextColor) return fallbackInk
            if ((node.textColor ushr 24) != 0) return node.textColor
        }
        if (node.kind == KIND_IMAGE && node.imageUrl.startsWith("exact-vec:") && node.width > 0f && node.height > 0f) {
            if ((node.textColor ushr 24) != 0) return node.textColor
            if (!node.hasTextColor) return fallbackInk
        }
        if (node.kind == KIND_SVG && node.width > 0f && node.height > 0f) {
            return vectors.currentColorOf(node.id, fallbackInk, themeState.onSurfaceArgb(false), themeState.onSurfaceArgb(true))
        }
        if (depth < MAX_SCENE_DEPTH) {
            for (id in node.readingChildren) {
                val child = scene.nodes[id] ?: continue
                if (child.isCovered || child.isDialogRoot || child.opacity <= 0f || (child.bgColor ushr 24) != 0 || (EXACT_GRADIENTS_ENABLED && scene.gradients.isPainted(child.id))) continue
                val colour = contentColour(scene, child, fallbackInk, depth + 1)
                if (colour != 0) return colour
            }
        }
        return if (depth == 0) fallbackInk else 0
    }

    fun drawImage(
        canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, originXPx: Float, originYPx: Float,
        hasRadius: Boolean, images: ImageStore, symbols: ExactSymbolRenderer, fallbackInk: Int,
    ) {
        if (!node.imageUrl.startsWith("exact-vec:")) {
            if (!BITMAP_IMAGES) return
            val requestW = if (node.animatingLayout) node.width * density else wPx
            val requestH = if (node.animatingLayout) node.height * density else hPx
            val bmp = images.getOrFetch(
                node.imageUrl, ceil(requestW).toInt(), ceil(requestH).toInt(), node.objectFit, tmpDstRect,
            ) ?: return
            drawFittedBitmap(canvas, bmp, node, wPx, hPx, originXPx, originYPx, hasRadius)
            return
        }
        val tint = if (node.hasTextColor) node.textColor else fallbackInk
        if ((tint ushr 24) == 0) return
        val align = originXPx.isFinite() && originYPx.isFinite()
        if (align) {
            canvas.save()
            canvas.translate(symbolShift(originXPx, wPx), symbolShift(originYPx, hPx))
        }
        symbols.draw(canvas, node.imageUrl, tint, wPx, hPx, pixelAligned = align)
        if (align) canvas.restore()
    }

    fun drawNodeText(
        canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float,
        isDarkMode: Boolean, fallbackInk: Int, originYPx: Float,
    ) {
        // Shape at the committed width once. Only the visible bounds change on a frame.
        val textWidth = node.textContentWidth * density
        val saveText = node.animatingLayout || node.fieldStyle != null
        if (saveText) canvas.save()
        if (node.animatingLayout) canvas.clipRect(0f, 0f, wPx, hPx)
        node.fieldStyle?.let { canvas.translate(it.left * density, it.top * density) }
        if (!scene.tier2.draw(canvas, node, density, isDarkMode)) {
            when {
                INLINE_PARAGRAPHS && node.children.isNotEmpty() -> drawParagraph(canvas, scene, node, textWidth, fallbackInk)
                // Keep the painted layout as the sole source of touch and caret offsets.
                CANVAS_SELECTION && node.text.isNotEmpty() && scene.selectionOwner(node) != null -> {
                    val color = if (node.hasTextColor) node.textColor else fallbackInk
                    obtainLayout(node, textWidth, color) { node.text }.draw(canvas)
                }
                node.text.isNotEmpty() -> drawTextFast(canvas, node, textWidth, fallbackInk, originYPx)
            }
        }
        if (saveText) canvas.restore()
    }

    fun drawButtonCaption(
        canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float,
        symbols: ExactSymbolRenderer, fallbackInk: Int,
    ) {
        val caption = scene.buttonCaption(node)
        val symbol = caption.symbol
        val face = caption.face ?: symbol ?: return
        fun tint(part: SceneNode): Int {
            val color = if (part.hasTextColor) part.textColor else fallbackInk
            val alpha = (color ushr 24) * (if (node.isDisabled) 0.38f else 1f)
            return (alpha.roundToInt() shl 24) or (color and 0xffffff)
        }
        val paint = measurer.drawPaintFor(
            face.fontSize, face.fontWeight, face.fontFamily, face.italic, face.tabularNums, tint(face),
            face.letterSpacing,
        )
        val size = if (symbol == null) 0f else {
            val points = if (symbol.fontSize > 0f) symbol.fontSize else 18f
            minOf(wPx, hPx, points * density)
        }
        val gap = if (symbol == null || caption.title.isEmpty()) 0f else 4f * density
        val room = (wPx - size - gap).coerceAtLeast(0f)
        val label = TextUtils.ellipsize(caption.title, paint, room, TextUtils.TruncateAt.END).toString()
        val textWidth = paint.measureText(label)
        val spacing = if (label.isEmpty()) 0f else gap
        val left = (wPx - textWidth - spacing - size) / 2
        val save = canvas.save()
        canvas.clipRect(0f, 0f, wPx, hPx)
        if (label.isNotEmpty()) {
            val x = if (caption.leading) left + size + spacing else left
            canvas.drawText(label, x, (hPx - paint.ascent() - paint.descent()) / 2, paint)
        }
        if (symbol != null) {
            val x = if (caption.leading) left else left + textWidth + spacing
            canvas.translate(x, (hPx - size) / 2)
            val symTint = tint(symbol)
            if ((symTint ushr 24) != 0) symbols.draw(canvas, symbol.imageUrl, symTint, size, size)
        }
        canvas.restoreToCount(save)
    }

    fun drawBackground(
        canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float,
        hasRadius: Boolean, bounds: RectF? = null,
    ) {
        if (!EXACT_GRADIENTS_ENABLED || (node.bgColor != 0 && !scene.gradients.isOpaque(node.id))) {
            val paint = if (hasRadius) fillPaint else rectFillPaint
            paint.color = node.bgColor
            drawFill(canvas, paint, node, wPx, hPx, hasRadius, bounds)
        }
        if (EXACT_GRADIENTS_ENABLED) {
            val gradient = scene.gradients.paintFor(node.id, wPx, hPx) ?: return
            drawFill(canvas, gradient, node, wPx, hPx, hasRadius, bounds)
            gradient.shader = null
        }
    }

    fun punchClearShape(canvas: Canvas, clear: Paint, node: SceneNode, wPx: Float, hPx: Float) {
        if (wPx <= 0f || hPx <= 0f) return
        val hasRadius = node.radiusTL > 0f || node.radiusTR > 0f || node.radiusBR > 0f || node.radiusBL > 0f
        drawFill(canvas, clear, node, wPx, hPx, hasRadius)
    }

    private fun drawFill(
        canvas: Canvas, paint: Paint, node: SceneNode, wPx: Float, hPx: Float,
        hasRadius: Boolean, bounds: RectF? = null,
    ) {
        if (!hasRadius) {
            canvas.drawRect(0f, 0f, wPx, hPx, paint)
        } else if (uniformRadius(node)) {
            val r = node.radiusTL * density
            if (bounds == null) {
                canvas.drawRoundRect(0f, 0f, wPx, hPx, r, r, paint)
            } else {
                canvas.drawRoundRect(bounds.left, bounds.top, bounds.right, bounds.bottom, r, r, paint)
            }
        } else {
            fillRoundPath(node, wPx, hPx)
            canvas.drawPath(tmpPath, paint)
        }
    }

    fun drawBorders(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
        if (CANVAS_BORDER_PATTERNS && node.drawPattern(canvas, wPx, hPx, density)) return
        drawBoxBorders(
            canvas = canvas,
            wPx = wPx,
            hPx = hPx,
            bt = node.borderTop * density,
            br = node.borderRight * density,
            bb = node.borderBottom * density,
            bl = node.borderLeft * density,
            cTop = node.borderColorTop,
            cRight = node.borderColorRight,
            cBottom = node.borderColorBottom,
            cLeft = node.borderColorLeft,
            uniformRadiusPx = if (hasRadius && uniformRadius(node)) node.radiusTL * density else 0f,
            strokePaint = strokePaint,
            fillPaint = fillPaint,
        )
    }

    private fun drawFittedBitmap(
        canvas: Canvas, bmp: Bitmap, node: SceneNode, wPx: Float, hPx: Float,
        originXPx: Float, originYPx: Float, hasRadius: Boolean,
    ) {
        // Keep the existing mask for rounded images and live layout.
        if (hasRadius || !originXPx.isFinite() || !originYPx.isFinite()) {
            drawBitmapAt(canvas, bmp, node, wPx, hPx, hasRadius)
            return
        }
        val x = bitmapPixel(originXPx, density)
        val y = bitmapPixel(originYPx, density)
        val width = bitmapPixel(originXPx + wPx, density) - x
        val height = bitmapPixel(originYPx + hPx, density) - y
        if (width <= 0f || height <= 0f) {
            drawBitmapAt(canvas, bmp, node, wPx, hPx, false)
            return
        }
        if (x == originXPx && y == originYPx) {
            drawBitmapAt(canvas, bmp, node, width, height, false)
            return
        }
        val save = canvas.save()
        canvas.translate(x - originXPx, y - originYPx)
        drawBitmapAt(canvas, bmp, node, width, height, false)
        canvas.restoreToCount(save)
    }

    private fun drawBitmapAt(
        canvas: Canvas,
        bmp: Bitmap,
        node: SceneNode,
        wPx: Float,
        hPx: Float,
        hasRadius: Boolean,
    ) {
        val bw = bmp.width.toFloat()
        val bh = bmp.height.toFloat()
        if (bw <= 0f || bh <= 0f) return
        // Authored transparent tint (`#00000000` or any alpha == 0) renders completely invisible.
        if (node.hasTextColor && (node.textColor ushr 24) == 0) return

        fitBitmap(tmpDstRect, node.objectFit, wPx, hPx)
        val filter = if (node.hasTextColor) tintFilter(node.textColor) else null
        if (hasRadius) {
            // Single hardware textured rounded-rect draw call via cached BitmapShader (avoids clipPath stalls & per-frame allocation).
            val shader = if (node.cachedShader != null &&
                node.cachedShaderBmp === bmp &&
                node.cachedShaderW == wPx &&
                node.cachedShaderH == hPx &&
                node.cachedShaderFit == node.objectFit
            ) {
                node.cachedShader!!
            } else {
                val created = BitmapShader(bmp, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
                shaderMatrix.setScale(tmpDstRect.width() / bw, tmpDstRect.height() / bh)
                shaderMatrix.postTranslate(tmpDstRect.left, tmpDstRect.top)
                created.setLocalMatrix(shaderMatrix)
                node.cachedShader = created
                node.cachedShaderBmp = bmp
                node.cachedShaderW = wPx
                node.cachedShaderH = hPx
                node.cachedShaderFit = node.objectFit
                created
            }
            shaderPaint.shader = shader
            shaderPaint.colorFilter = filter
            val drawLeft = maxOf(0f, tmpDstRect.left)
            val drawTop = maxOf(0f, tmpDstRect.top)
            val drawRight = minOf(wPx, tmpDstRect.right)
            val drawBottom = minOf(hPx, tmpDstRect.bottom)
            if (uniformRadius(node)) {
                val r = node.radiusTL * density
                canvas.drawRoundRect(drawLeft, drawTop, drawRight, drawBottom, r, r, shaderPaint)
            } else {
                fillRoundPath(node, wPx, hPx)
                canvas.drawPath(tmpPath, shaderPaint)
            }
            shaderPaint.colorFilter = null
            shaderPaint.shader = null
            return
        }

        bitmapPaint.colorFilter = filter
        tmpSrcRect.set(0, 0, bmp.width, bmp.height)
        val needsClip = tmpDstRect.left < 0f || tmpDstRect.top < 0f || tmpDstRect.right > wPx || tmpDstRect.bottom > hPx
        if (needsClip) {
            val s = canvas.save()
            canvas.clipRect(0f, 0f, wPx, hPx)
            canvas.drawBitmap(bmp, tmpSrcRect, tmpDstRect, bitmapPaint)
            canvas.restoreToCount(s)
        } else {
            canvas.drawBitmap(bmp, tmpSrcRect, tmpDstRect, bitmapPaint)
        }
        bitmapPaint.colorFilter = null
    }

    private fun tintFilter(color: Int): PorterDuffColorFilter {
        val cached = lastTintFilter
        if (cached != null && color == lastTintColor) return cached
        lastTintColor = color
        return PorterDuffColorFilter(color, PorterDuff.Mode.SRC_IN).also { lastTintFilter = it }
    }

    private fun drawTextFast(canvas: Canvas, node: SceneNode, wPx: Float, fallbackInk: Int, originYPx: Float) {
        val color = if (node.hasTextColor) node.textColor else fallbackInk
        if (node.singleLineState != 2) {
            val drawPaint = measurer.drawPaintFor(
                node.fontSize,
                node.fontWeight,
                node.fontFamily,
                node.italic,
                node.tabularNums,
                color,
                node.letterSpacing,
            )
            if (node.singleLineState == 0) {
                val text = node.text
                if (text.indexOf('\n') < 0 && (!node.noWrap || (text.indexOf('\r') < 0 && text.indexOf('\t') < 0))) {
                    val tw = drawPaint.measureText(text)
                    val room = if (node.ellipsize) ceil(wPx) else wPx + 1.5f
                    if (tw <= room || (node.noWrap && !node.ellipsize)) {
                        node.singleLineState = 1
                        node.singleLineWidthPx = tw
                    } else {
                        node.singleLineState = 2
                    }
                } else {
                    node.singleLineState = 2
                }
            }
            if (node.singleLineState == 1) {
                val tw = node.singleLineWidthPx
                val tx = when (node.textAlign) {
                    1 -> ((wPx - tw) * 0.5f).coerceAtLeast(0f)
                    2 -> (wPx - tw).coerceAtLeast(0f)
                    else -> 0f
                }
                val baseline = lineBaseline(node.lineHeight * density, drawPaint.ascent(), drawPaint.descent())
                canvas.drawText(node.text, tx, baseline, drawPaint)
                return
            }
        }
        val phase = if (node.lineHeight > 0f && !node.animatingLayout && !node.animatingTranslation) {
            textOriginPhase(originYPx + (node.fieldStyle?.top ?: 0f) * density)
        } else 0f
        obtainLayout(node, wPx, color, phase) { node.text }.draw(canvas)
    }

    internal inline fun obtainLayout(
        node: SceneNode,
        wPx: Float,
        color: Int,
        baselinePhase: Float = 0f,
        content: () -> CharSequence,
    ): StaticLayout {
        val widthInt = ceil(wPx).toInt().coerceAtLeast(1)
        val cached = node.cachedLayout
        if (cached != null && node.cachedLayoutWidthPx == widthInt && node.cachedLayoutPhase == baselinePhase) {
            return cached
        }
        val drawPaint = measurer.drawPaintFor(
            node.fontSize,
            node.fontWeight,
            node.fontFamily,
            node.italic,
            node.tabularNums,
            color,
            node.letterSpacing,
        )
        val align = when (node.textAlign) {
            1 -> Layout.Alignment.ALIGN_CENTER
            2 -> Layout.Alignment.ALIGN_OPPOSITE
            else -> Layout.Alignment.ALIGN_NORMAL
        }
        val layout = textLayout(
            content(), drawPaint, widthInt, align, node.lineHeight * density, node.maxLines, node.ellipsize,
            baselinePhase,
        )
        node.cachedLayout = layout
        node.cachedLayoutWidthPx = widthInt
        node.cachedLayoutPhase = baselinePhase
        return layout
    }

    fun clipOverflow(canvas: Canvas, node: SceneNode, hasRadius: Boolean, bounds: RectF?) {
        val x = node.clipX
        val y = node.clipY
        val right = x + node.clipW
        val bottom = y + node.clipH
        if (!hasRadius || right <= x || bottom <= y) {
            canvas.clipRect(x * density, y * density, right * density, bottom * density)
            return
        }
        // ClipRect follows the padding edge. Reduce each corner by the border
        // on that axis, keeping the cutout concentric with the painted border.
        val r = (node.shownWidth - right).coerceAtLeast(0f)
        val b = (node.shownHeight - bottom).coerceAtLeast(0f)
        tmpRadii[0] = (node.radiusTL - x).coerceAtLeast(0f) * density
        tmpRadii[1] = (node.radiusTL - y).coerceAtLeast(0f) * density
        tmpRadii[2] = (node.radiusTR - r).coerceAtLeast(0f) * density
        tmpRadii[3] = (node.radiusTR - y).coerceAtLeast(0f) * density
        tmpRadii[4] = (node.radiusBR - r).coerceAtLeast(0f) * density
        tmpRadii[5] = (node.radiusBR - b).coerceAtLeast(0f) * density
        tmpRadii[6] = (node.radiusBL - x).coerceAtLeast(0f) * density
        tmpRadii[7] = (node.radiusBL - b).coerceAtLeast(0f) * density
        tmpRectF.set(x * density, y * density, right * density, bottom * density)
        tmpPath.rewind()
        tmpPath.addRoundRect(bounds ?: tmpRectF, tmpRadii, Path.Direction.CW)
        canvas.clipPath(tmpPath)
    }

    private fun fillRoundPath(n: SceneNode, wPx: Float, hPx: Float) {
        tmpPath.rewind()
        tmpRectF.set(0f, 0f, wPx, hPx)
        val tl = n.radiusTL * density
        val tr = n.radiusTR * density
        val br = n.radiusBR * density
        val bl = n.radiusBL * density
        tmpRadii[0] = tl; tmpRadii[1] = tl
        tmpRadii[2] = tr; tmpRadii[3] = tr
        tmpRadii[4] = br; tmpRadii[5] = br
        tmpRadii[6] = bl; tmpRadii[7] = bl
        tmpPath.addRoundRect(tmpRectF, tmpRadii, Path.Direction.CW)
    }
}
