package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import java.nio.ByteBuffer

internal const val CANVAS_BORDER_PATTERNS = false
typealias PatternNode = RouteNode
internal typealias BorderStroke = Paint

internal fun SceneNode.clearPatternStamp() {}
internal fun SceneNode.replacePattern(stamp: Int) {}
internal fun SceneNode.hasPattern() = false
internal fun SceneNode.layerWidth(px: Float, density: Float) = px
internal fun SceneNode.layerHeight(px: Float, density: Float) = px
internal fun SceneState.readBorderPatterns(buf: ByteBuffer, stamp: Int) {}
internal fun SceneNode.drawPattern(canvas: Canvas, width: Float, height: Float, density: Float) = false
internal fun BorderStroke.bindPattern(node: SceneNode?) = false
internal fun BorderStroke.drawPattern(canvas: Canvas, width: Float, height: Float, density: Float) = false
