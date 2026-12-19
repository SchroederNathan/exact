package exact.android

import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.exact.scene.ShadowWire

// One light/dark layer and a two-layer outer/inset style from the Rust transport test.
private const val SOFT = "RVhTSAEBAAAAAAAAAIA/AABAQAAAAAAKAAAATQAAAA=="
private const val MIXED = "RVhTSAECAAAAAEAAAIBAAACgQAAAgL+A/4pCgP+KQgEAAAAAAACAPwAAAEAAAAAA//////////8="

private fun shadowDelta(
    payload: String? = SOFT,
    whole: Boolean = false,
    paint: Boolean = true,
    dark: Int = 0,
    generation: Int = 4,
    count: Int = 1,
    renew: Boolean = false,
    mounted: Int = 4,
): ByteArray {
    val buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN)
    buf.putLong(if (whole) 1L else 2L).putInt(1).put((if (whole) 1 else 0).toByte())
    buf.putInt(1).putInt(7).putInt(0)
    if (renew) buf.putInt(1).putInt(7) else buf.putInt(0)
    buf.putInt(1).putInt(7)
    val geometry = whole || !paint
    buf.put(((if (geometry) MASK_GEOM else 0) or (if (paint) MASK_PAINT else 0)).toByte())
    if (geometry) {
        buf.putInt(mounted).put(KIND_BOX.toByte()).put(ROLE_NONE.toByte())
        buf.putInt(0).putInt(0)
        buf.putFloat(0f).putFloat(0f).putFloat(80f).putFloat(44f).put(0.toByte())
    }
    if (paint) {
        repeat(9) { buf.putInt(0) }
        repeat(4) { buf.putFloat(18f) }
    }
    repeat(4) { buf.putInt(0) }
    if (payload != null) {
        buf.put("EXSH".toByteArray()).putInt(count)
        repeat(count) {
            buf.putInt(7).putInt(generation).put(dark.toByte())
            buf.putInt(payload.length).put(payload.toByteArray())
        }
    }
    return buf.array().copyOf(buf.position())
}

private fun SceneNode.shadowInk(index: Int) = checkNotNull(shadows)[index].ink

internal fun testBoxShadows() {
    val scene = SceneState()
    scene.applyDelta(shadowDelta(whole = true))
    val owner = scene.nodes.getValue(7)
    val parent = SceneNode(9)
    scene.nodes[9] = parent
    owner.parentId = 9
    parent.children = intArrayOf(7)
    check(owner.hasShadows() && owner.shadowInk(0) == 0x0a000000)
    check(!scene.isOverflowAncestor(7) && !scene.isOverflowAncestor(9))
    check(owner.shadowOverflow(scene) >= 5.5f && parent.shadowOverflow(scene) > 0f)
    check(owner.shadowIntersects(scene, 0f, 0f, 80f, 44f, 0f, 80f, 45f, 60f))
    check(!owner.shadowIntersects(scene, 0f, 0f, 80f, 44f, 0f, 80f, 80f, 90f))
    parent.clipEnabled = true
    scene.markEnclosingRowDirty(9)
    check(parent.shadowOverflow(scene) == 0f && owner.shadowOverflow(scene) > 0f)
    parent.clipEnabled = false
    owner.renderDirty = false
    parent.renderDirty = false
    scene.applyDelta(shadowDelta(dark = 1))
    check(owner.shadowInk(0) == 0x4d000000)
    check(owner.renderDirty && parent.renderDirty)
    scene.applyDelta(shadowDelta(MIXED))
    check(owner.shadowInk(0) == 0x80428aff.toInt() && owner.shadowInk(1) == -1)
    val outer = checkNotNull(ShadowWire.decode(MIXED)).first()
    val shape = ShadowShape(owner, 80f, 44f, 1f, outer)
    check(shape.left == 3f && shape.top == 5f && shape.right == 81f && shape.bottom == 47f)
    check(shape.radii[0] == 17f && shape.sigma == 2.5f)
    val inset = ShadowShape(owner, 160f, 88f, 2f, outer.copy(inset = true, spread = 2f))
    check(inset.left == 8f && inset.top == 12f && inset.radii[0] == 32f)
    val capsule = SceneNode(10)
    val spread = outer.copy(spread = 3f)
    val square = ShadowShape(capsule, 160f, 88f, 2f, spread)
    check(square.left == -2f && square.right == 170f)
    check(square.radii.all { it == 0f }) { "Outer spread must preserve square corners" }
    capsule.radiusTL = 40f
    val asymmetric = ShadowShape(capsule, 80f, 44f, 1f, outer)
    check(asymmetric.clipRadii[0] == 40f && asymmetric.clipRadii[2] == 0f)
    val expanded = ShadowShape(capsule, 80f, 44f, 1f, spread)
    check(expanded.radii[0] == 43f && expanded.radii[2] == 0f)
    capsule.radiusTL = 999f
    capsule.radiusTR = 999f
    capsule.radiusBR = 999f
    capsule.radiusBL = 999f
    capsule.borderTop = 1f
    capsule.borderLeft = 2f
    val padded = ShadowShape(capsule, 80f, 44f, 1f, outer.copy(inset = true, spread = 2f))
    check(padded.clipLeft == 2f && padded.clipTop == 1f)
    check(padded.clipRadii[0] == 20f && padded.clipRadii[1] == 21f)
    check(padded.radii[0] == 18f && padded.radii[1] == 19f)
    val style = checkNotNull(owner.shadows).first()
    check(style.inkAt(1f) == 0x80428aff.toInt())
    check(style.inkAt(0.5f) == 0x40428aff && style.inkAt(0f) == 0x00428aff)
    val cached = style.shape(owner, 80f, 44f, 1f)
    check(cached === style.shape(owner, 80f, 44f, 1f))
    check(cached !== style.shape(owner, 80f, 45f, 1f))
    scene.applyDelta(shadowDelta(null, paint = false))
    check(owner.hasShadows())
    owner.renderDirty = false
    scene.applyDelta(shadowDelta(null))
    check(!owner.hasShadows() && owner.renderDirty && parent.shadowOverflow(scene) == 0f)
    for (renew in listOf(true, false)) {
        val next = SceneState()
        next.applyDelta(shadowDelta(whole = true))
        next.applyDelta(shadowDelta(null, paint = false, renew = renew, mounted = if (renew) 4 else 8))
        check(!next.nodes.getValue(7).hasShadows())
    }
    owner.reset(11)
    check(!owner.hasShadows() && owner.shadowOverflow(scene) == 0f)
    for (corrupt in listOf(
        shadowDelta(generation = 9), shadowDelta(count = 2), shadowDelta(dark = 2),
        shadowDelta(SOFT.dropLast(4)), shadowDelta(paint = false), shadowDelta(count = 0),
        shadowDelta("A".repeat(ShadowWire.MAX_WIRE_BYTES + 1)),
    )) {
        val fresh = SceneState()
        fresh.applyDelta(shadowDelta(whole = true))
        check(runCatching { fresh.applyDelta(corrupt) }.isFailure)
    }
}
