package exact.android.images

import exact.android.OwnerGate
import exact.android.SceneNode
import exact.android.SceneState

internal const val HAS_IMAGE_ERRORS = false
typealias ImageErrorState = Any

data class ImageDemandSpec(
    val url: String,
    val widthPx: Int,
    val heightPx: Int,
    val fit: Int,
    val priority: Int,
)

internal inline fun imageDemandSpec(
    url: String, widthPx: Int, heightPx: Int, fit: Int, priority: Int, node: SceneNode,
) = ImageDemandSpec(url, widthPx, heightPx, fit, priority)

// The build discards these signatures after Kotlin folds the HAS_IMAGE_ERRORS guards.
internal var ImageStore.errors: ImageErrors
    get() = error("image errors were not selected")
    set(_) = error("image errors were not selected")

internal class ImageErrors(stillFailed: (ImageCacheKey) -> Boolean) {
    fun drain() {}
    fun clear() {}
    fun failed(keys: Collection<ImageCacheKey>) {}
    fun decoded(keys: Set<ImageCacheKey>, missed: Collection<ImageCacheKey>?) {}
    fun sync(live: List<ImageDemandSpec>, scene: SceneState?) = false
    fun offer(spec: ImageDemandSpec) = false
}

internal fun ImageStore.suspendImageErrors() {}

internal fun ImageStore.dispatchImageErrors(
    scene: SceneState,
    owner: OwnerGate,
    handle: () -> Long,
    nowMs: () -> Long,
    settle: (() -> Unit) -> Unit,
) {}
