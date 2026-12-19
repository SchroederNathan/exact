package exact.android.images

import exact.android.ExactNativeViewHost
import exact.android.KIND_IMAGE
import exact.android.SceneNode
import exact.android.SceneState
import exact.android.captureImageNode

// Only one cached source and size. Delivery and recovery use the production image results.
internal data class ImageCacheKey(val url: String)
internal class ImageDemandSpec(val url: String) : ImageTarget()
internal fun ImageDemandSpec.key() = ImageCacheKey(url)

internal class ImageStore : ImageEventHost() {
    fun stillFailed(key: ImageCacheKey): Boolean = error("Unexpected cache miss for $key")
}

internal class CachedImage(private val scene: SceneState, private val store: ImageStore) {
    private val spec = ImageDemandSpec("assets/avatar.png").apply { captureImageNode(4) }
    private val accepted = ArrayList<Int>()

    init {
        store.results = ImageResults(scene, store::stillFailed) { image, settle ->
            check(image.kind == IMAGE_LOAD && image.id == spec.nodeId && image.revision == scene.revision)
            check(checkNotNull(store.results).canPost(image))
            accepted.add(image.generation)
            settle(false)
        }
        scene.generation = 1
        scene.roots += spec.nodeId
        mount(1)
        hit()
        check(accepted == listOf(1))
    }

    private fun mount(generation: Int) {
        scene.nodes[spec.nodeId] = SceneNode(spec.nodeId).also {
            it.kind = KIND_IMAGE
            it.generation = generation
            it.mountedAt = scene.revision
            it.imageUrl = spec.url
        }
    }

    private fun hit() {
        store.syncTargets(listOf(spec))
        store.reportCached(spec, true)
        store.flushTargets()
    }

    fun checkRecovery(host: ExactNativeViewHost) {
        check(scene.revision == 0L && scene.nodes.isEmpty())
        check(host.publishScene(2L, whole = true, onCanvasUpdated = {
            scene.revision = 2L
            scene.generation = 1
            scene.roots = intArrayOf(spec.nodeId)
            mount(1)
        }, onSyncDialogs = {}) == null)
        hit()
        check(accepted == listOf(1)) { "Native recovery replayed an accepted image load: $accepted" }

        scene.revision++
        mount(2)
        hit()
        check(accepted == listOf(1, 2)) { "A replacement mount lost its cached load" }
    }
}
