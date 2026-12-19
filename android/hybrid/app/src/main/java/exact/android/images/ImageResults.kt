package exact.android.images

import exact.android.KIND_IMAGE
import exact.android.SceneNode
import exact.android.SceneState

// NativeEvent ordinals checked against the scene table by the hybrid session test.
internal const val IMAGE_LOAD = 21
internal const val IMAGE_ERROR = 38

/** The owner never reads mutable scene nodes. Each post has its own identity. */
internal class ImageDelivery(
    val revision: Long,
    val id: Int,
    val generation: Int,
    val key: ImageCacheKey,
    val kind: Int,
)

/** A source can change without renewing the node. A size change keeps an accepted result. */
private class ImageRequest(node: SceneNode, val document: Int, var key: ImageCacheKey) {
    val id = node.id
    val generation = node.generation
    var mountedAt = node.mountedAt
    var demanded = true
    var delivered = false
    var refusedAt = 0L
    var kind = 0

    fun current(scene: SceneState, restoring: Boolean): Boolean {
        val node = scene.nodes[id] ?: return false
        if (scene.generation != document || node.generation != generation ||
            node.kind != KIND_IMAGE || node.imageUrl != key.url
        ) return false
        if (restoring) mountedAt = node.mountedAt
        return mountedAt == node.mountedAt
    }

    fun eligible(scene: SceneState): Boolean {
        if (!demanded || scene.revision == 0L || refusedAt == scene.revision || !current(scene, false)) return false
        val node = scene.nodes[id] ?: return false
        return !node.inert && !node.isDisabled
    }
}

/** Workers report bitmap outcomes. The UI owns mounts and posts one callback per settlement. */
internal class ImageResults(
    private val scene: SceneState,
    private val stillFailed: (ImageCacheKey) -> Boolean,
    private val post: (ImageDelivery, (Boolean) -> Unit) -> Unit,
) {
    private val active = LinkedHashMap<Int, ImageRequest>()
    private val pending = LinkedHashSet<ImageRequest>()
    private val outcomes = HashMap<ImageCacheKey, Boolean>()
    private var recovering = false
    private var sending: ImageDelivery? = null
    @Volatile private var queued: ImageDelivery? = null

    // A shared download may decode one size and fail another. Retain the last outcome
    // even if the bitmap leaves the RAM cache before the UI receives its frame.
    @Synchronized
    fun complete(keys: Set<ImageCacheKey>, missed: Set<ImageCacheKey>?) {
        for (key in keys) outcomes[key] = missed == null || key !in missed
    }

    @Synchronized
    private fun collect() {
        if (outcomes.isEmpty()) return
        for (request in active.values) {
            val loaded = outcomes[request.key] ?: continue
            offer(request, loaded)
        }
        outcomes.clear()
    }

    private fun offer(request: ImageRequest, loaded: Boolean): Boolean {
        if (request.delivered || request.kind == IMAGE_LOAD) return false
        if (request.kind == IMAGE_ERROR && !loaded) return false
        request.kind = if (loaded) IMAGE_LOAD else IMAGE_ERROR
        pending.add(request)
        if (queued?.id == request.id && queued?.kind != request.kind) queued = null
        return true
    }

    fun cached(spec: ImageDemandSpec, loaded: Boolean): Boolean {
        // The first sibling may have completed on a worker before this cache hit.
        // Preserve arrival order when both results reach the UI in one frame.
        collect()
        val request = active[spec.nodeId] ?: return false
        return offer(request, loaded)
    }

    fun sync(specs: List<ImageDemandSpec>): Boolean {
        if (recovering && scene.revision == 0L) return false
        // A worker can finish just before a route is covered or a dialog closes.
        collect()
        active.values.removeAll {
            it.demanded = false
            if (it.current(scene, recovering)) return@removeAll false
            pending.remove(it)
            if (queued?.id == it.id) queued = null
            true
        }
        recovering = false
        for (spec in specs) {
            val node = scene.nodes[spec.nodeId] ?: continue
            if (node.kind != KIND_IMAGE || node.imageUrl != spec.url) continue
            val key = spec.key()
            val request = active.getOrPut(node.id) { ImageRequest(node, scene.generation, key) }
            request.demanded = true
            if (request.key != key) {
                pending.remove(request)
                request.key = key
                request.kind = 0
                request.refusedAt = 0L
            }
        }
        queued?.let {
            val request = active[it.id]
            if (scene.revision != it.revision || request == null ||
                request.key != it.key || !request.eligible(scene)
            ) queued = null
        }
        return sending == null && pending.any { it.eligible(scene) }
    }

    /** A torn delta is not evidence that every displayed image unmounted. */
    fun suspendDelivery() {
        queued = null
        recovering = true
    }

    fun clear() {
        queued = null
        sending = null
        active.clear()
        pending.clear()
        synchronized(this) { outcomes.clear() }
    }

    // Probe the flight before locking the worker batch. A worker publishes under its flight lock.
    private fun unresolved(key: ImageCacheKey) =
        stillFailed(key) && synchronized(this) { outcomes[key] != true }

    fun canPost(image: ImageDelivery): Boolean =
        (image.kind == IMAGE_LOAD || unresolved(image.key)) && queued === image

    fun refused(image: ImageDelivery) {
        if (queued === image) active[image.id]?.refusedAt = image.revision
    }

    fun flush() {
        if (sending != null || recovering) return
        collect()
        val request = pending.firstOrNull {
            it.eligible(scene) && (it.kind == IMAGE_LOAD || unresolved(it.key))
        } ?: return
        val image = ImageDelivery(scene.revision, request.id, request.generation, request.key, request.kind)
        sending = image
        queued = image
        post(image) settled@{ retry ->
            if (sending !== image) return@settled
            queued = null
            sending = null
            // Leave a refused or deferred result pending only while its size and mount survive.
            // An accepted callback counts even when its own handler resized the image.
            if (!retry) {
                request.delivered = true
                pending.remove(request)
            }
            flush()
        }
    }
}

open class ImageTarget {
    internal var nodeId = 0
}

open class ImageEventHost {
    internal var results: ImageResults? = null

    internal fun syncTargets(specs: List<ImageDemandSpec>) = results?.sync(specs) == true
    internal fun flushTargets() = results?.flush()
    internal fun clearTargets() = results?.clear()
    internal fun reportCached(spec: ImageDemandSpec?, loaded: Boolean) =
        spec != null && results?.cached(spec, loaded) == true
    internal fun reportOutcomes(keys: Set<ImageCacheKey>, missed: Set<ImageCacheKey>?) =
        results?.complete(keys, missed)
}
