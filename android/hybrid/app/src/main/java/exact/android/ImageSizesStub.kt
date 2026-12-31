@file:Suppress("UNUSED_PARAMETER", "NOTHING_TO_INLINE")

package exact.android.images

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.util.LruCache
import android.util.Size
import exact.android.GIVEN
import exact.android.OwnerGate
import exact.android.SceneState
import exact.android.UNIFORM

internal const val IMAGE_SIZES = false
internal const val FLAG_IMAGE_SIZE = 0
typealias ImageSizeHost = ImageEventHost
typealias ImageSizeTarget = ImageTarget
internal typealias Decoded = Bitmap
internal inline val Bitmap.bitmap get() = this
internal inline val Bitmap.isGiven get() = UNIFORM && this === GIVEN
internal inline fun Decoded.given() = if (UNIFORM) GIVEN else this
@Suppress("UNUSED_PARAMETER")
internal inline fun decoded(bitmap: Bitmap, natural: android.util.Size): Decoded = bitmap
internal inline fun Decoded.with(bitmap: Bitmap) = bitmap
internal inline fun decodeImage(src: ImageDecoder.Source, configure: ImageDecoder.OnHeaderDecodedListener) =
    ImageDecoder.decodeBitmap(src, configure)

internal var ImageDemandSpec.measureId: Int
    get() = 0
    set(value) {}
internal fun ImageStore.bindImageSizes(
    scene: SceneState,
    owner: OwnerGate,
    handle: () -> Long,
    drain: (() -> Unit) -> Unit,
) {}
internal val ImageStore.sizes: ImageSizesStub? get() = null

internal class ImageSizesStub {
    fun beginScene(live: Set<String>) {}
    fun demand(id: Int, key: ImageCacheKey) {}
    fun endScene() = false
    fun decoded(key: ImageCacheKey, image: Decoded) {}
    fun found(key: ImageCacheKey, natural: Size) {}
    fun again(key: ImageCacheKey) {}
    fun reuse(
        key: ImageCacheKey,
        widthPx: Int,
        heightPx: Int,
        cache: LruCache<ImageCacheKey, Decoded>,
        files: Any,
    ) = key
    fun flush() {}
}
