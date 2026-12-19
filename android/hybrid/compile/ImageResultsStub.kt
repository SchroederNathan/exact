@file:Suppress("UNUSED_PARAMETER")

package exact.android.images

typealias ImageTarget = Any
typealias ImageEventHost = Any

internal fun ImageStore.syncTargets(specs: List<ImageDemandSpec>) = false
internal fun ImageStore.flushTargets() {}
internal fun ImageStore.clearTargets() {}
internal fun ImageStore.reportCached(spec: ImageDemandSpec?, loaded: Boolean) = false
internal fun ImageStore.reportOutcomes(keys: Set<ImageCacheKey>, missed: Set<ImageCacheKey>?) {}
