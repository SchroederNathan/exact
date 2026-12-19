package exact.android.images

import exact.android.KIND_IMAGE
import exact.android.SceneNode
import exact.android.SceneState
import java.util.TreeSet

internal const val HAS_IMAGE_ERRORS = true

data class ImageDemandSpec(
    val url: String,
    val widthPx: Int,
    val heightPx: Int,
    val fit: Int,
    val priority: Int,
    val node: Int,
    val generation: Int,
    val mountedAt: Long,
) {
    internal constructor(url: String, widthPx: Int, heightPx: Int, priority: Int, node: SceneNode) :
        this(url, widthPx, heightPx, node.objectFit, priority, node.id, node.generation, node.mountedAt)
}

open class ImageErrorState {
    internal lateinit var errors: ImageErrors
    internal var results: ImageResults? = null
}

internal fun ImageStore.suspendImageErrors() = errors.suspendDelivery()

/** Workers report the last outcome per key. Only the UI thread touches mounts and scene state. */
internal class ImageErrors(
    private val includeLoads: Boolean = false,
    private val stillFailed: (ImageCacheKey) -> Boolean,
) {
    private class Mount(var spec: ImageDemandSpec, var loaded: Boolean) {
        var demanded = true
        var refusedAt: Long? = null
    }

    private var failedByKey = HashMap<ImageCacheKey, Boolean>()
    private var live = emptyList<ImageDemandSpec>()
    private var scene: SceneState? = null
    private var generation: Int? = null
    private var recovering = false
    private val seen = HashMap<Int, Mount>()
    // Keep cached hits and failures in arrival order across successive source replacements.
    private val pending: MutableSet<Int> = if (includeLoads) LinkedHashSet() else TreeSet()
    val sendingLoad: Boolean get() = sending?.loaded == true
    private var sending: Mount? = null
    // The mount can resize while its callback settles. Only a failed size may retry.
    private var retryKey: ImageCacheKey? = null
    private var queuedAt = 0L
    @Volatile private var queued: ImageDemandSpec? = null

    @Synchronized
    fun failed(keys: Collection<ImageCacheKey>) {
        for (key in keys) failedByKey[key] = true
    }

    /** A decoded thumbnail and a failed larger size can belong to one flight. */
    @Synchronized
    fun decoded(keys: Set<ImageCacheKey>, missed: Collection<ImageCacheKey>?) {
        for (key in keys) failedByKey[key] = false
        if (missed != null) failed(missed)
    }

    fun drain() {
        val batch = synchronized(this) {
            if (failedByKey.isEmpty()) return
            val outcomes = failedByKey
            failedByKey = HashMap()
            val active = retryKey
            if (active != null && outcomes[active] == false) failedByKey[active] = false
            outcomes
        }
        val ids = pending.iterator()
        while (ids.hasNext()) {
            val id = ids.next()
            val mount = seen.getValue(id)
            if (!mount.loaded && batch[mount.spec.key()] == false) {
                ids.remove()
                seen.remove(id)
            }
        }
        for (spec in live) {
            val failed = batch[spec.key()] ?: continue
            if (failed || includeLoads) offer(spec, loaded = !failed)
        }
    }

    fun clear() {
        queued = null
        synchronized(this) { failedByKey.clear() }
        seen.clear()
        pending.clear()
        live = emptyList()
        scene = null
        generation = null
        sending = null
        retryKey = null
        recovering = false
    }

    /** Keep the last demands until a whole snapshot can identify surviving mounts. */
    fun suspendDelivery() {
        queued = null
        recovering = true
    }

    /** A covered or hidden subtree loses its fetch demand but keeps its mounted images. */
    fun sync(live: List<ImageDemandSpec>, scene: SceneState? = null): Boolean {
        // A worker can finish just before the scene hides its target and before the UI batch runs.
        if (this.live.isNotEmpty()) drain()
        this.live = live
        if (this.scene !== scene || generation != scene?.generation) {
            queued = null
            seen.clear()
            pending.clear()
        }
        this.scene = scene
        generation = scene?.generation
        val restore = recovering
        recovering = false
        if (seen.isEmpty()) return false
        val absent = HashSet(seen.keys)
        for (spec in live) {
            val mount = seen[spec.node] ?: continue
            absent.remove(spec.node)
            val old = mount.spec
            if (old.generation != spec.generation || old.url != spec.url ||
                (!restore && old.mountedAt != spec.mountedAt) ||
                (spec.node in pending && old.key() != spec.key())
            ) {
                retire(spec.node)
            } else {
                if (mount === sending && old.key() != spec.key()) {
                    retryKey = null
                    queued = null
                }
                mount.spec = spec
                mount.demanded = true
            }
        }
        for (id in absent) {
            val mount = seen.getValue(id)
            val old = mount.spec
            val node = scene?.nodes?.get(id)
            if (node == null || node.kind != KIND_IMAGE || node.imageUrl != old.url ||
                node.generation != old.generation || (!restore && node.mountedAt != old.mountedAt)
            ) {
                retire(id)
            } else {
                if (restore) mount.spec = old.copy(mountedAt = node.mountedAt)
                mount.demanded = false
            }
        }
        sending?.let { mount ->
            if (queuedAt != (scene?.revision ?: 0L) || seen[mount.spec.node] !== mount ||
                !eligible(mount) || queued?.key() != mount.spec.key()
            ) queued = null
        }
        return sending == null && pending.any { eligible(seen.getValue(it)) }
    }

    private fun retire(id: Int) {
        seen.remove(id)
        pending.remove(id)
    }

    private fun eligible(mount: Mount): Boolean {
        if (recovering) return false
        val scene = scene ?: return mount.refusedAt == null
        if (!mount.demanded || scene.revision == 0L || mount.refusedAt == scene.revision) return false
        val node = scene.nodes[mount.spec.node] ?: return false
        // Authored inertness is projected onto each node, including the modal boundary.
        return !node.inert && !node.isDisabled
    }

    fun offer(spec: ImageDemandSpec, loaded: Boolean = false): Boolean {
        seen[spec.node]?.let {
            if (it === sending && retryKey == null && it.spec.key() == spec.key()) {
                retryKey = spec.key()
                it.loaded = loaded
            } else if (loaded && (it === sending || spec.node in pending)) {
                // If the error has not reached the owner yet, retry as a load after recovery.
                it.loaded = true
            }
            return false
        }
        val mount = Mount(spec, loaded)
        seen[spec.node] = mount
        pending.add(spec.node)
        return eligible(mount)
    }

    // Flight completion can race the cache probe. Never hold our lock while probing a flight.
    private fun unresolved(key: ImageCacheKey) =
        stillFailed(key) && synchronized(this) { failedByKey[key] != false }

    fun canPost(target: ImageDemandSpec) = unresolved(target.key()) && queued === target

    fun canPost(node: Int, generation: Int, loaded: Boolean): Boolean {
        val target = queued ?: return false
        if (target.node != node || target.generation != generation) return false
        return (loaded || unresolved(target.key())) && queued === target
    }

    private fun next(): Mount? {
        val ids = pending.iterator()
        while (ids.hasNext()) {
            val id = ids.next()
            val mount = seen.getValue(id)
            if (!eligible(mount)) continue
            ids.remove()
            if (mount.loaded || unresolved(mount.spec.key())) return mount
            seen.remove(id)
        }
        return null
    }

    fun refused(revision: Long) {
        if (queued != null) sending?.refusedAt = revision
    }

    /** An action can replace another image. Wait for its scene before taking the next target. */
    fun dispatch(post: (ImageDemandSpec, (Boolean) -> Unit) -> Unit) {
        if (sending != null) return
        drain()
        val mount = next() ?: return
        sending = mount
        retryKey = mount.spec.key()
        queuedAt = scene?.revision ?: 0L
        queued = mount.spec
        post(mount.spec) done@{ retry ->
            if (sending !== mount) return@done
            queued = null
            sending = null
            val id = mount.spec.node
            if (retry && seen[id] === mount) {
                if (retryKey != null) pending.add(id) else seen.remove(id)
            }
            retryKey = null
            dispatch(post)
        }
    }
}
