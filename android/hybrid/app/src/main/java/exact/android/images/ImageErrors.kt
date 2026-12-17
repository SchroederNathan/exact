package exact.android.images

import java.util.TreeSet

internal const val HAS_IMAGE_ERRORS = true

/** Workers report the last outcome per key. Only the UI thread touches mounts or posts events. */
internal class ImageErrors(private val stillFailed: (ImageCacheKey) -> Boolean) {
    private class Mount(var spec: ImageDemandSpec)

    private var failedByKey = HashMap<ImageCacheKey, Boolean>()
    private var live = emptyList<ImageDemandSpec>()
    private val seen = HashMap<Int, Mount>()
    private val pending = TreeSet<Int>()
    private var sending = false

    @Synchronized
    fun failed(keys: Collection<ImageCacheKey>) {
        for (key in keys) failedByKey[key] = true
    }

    /** A decoded thumbnail and a failed larger size can belong to one flight. */
    @Synchronized
    fun decoded(keys: Set<ImageCacheKey>, missed: List<ImageCacheKey>?) {
        for (key in keys) failedByKey[key] = false
        if (missed != null) failed(missed)
    }

    fun drain() {
        // Settlement puts a refused target back in pending before we apply any recovery.
        if (sending) return
        val batch = synchronized(this) {
            if (failedByKey.isEmpty()) return
            failedByKey.also { failedByKey = HashMap() }
        }
        val ids = pending.iterator()
        while (ids.hasNext()) {
            val id = ids.next()
            if (batch[seen.getValue(id).spec.key()] == false) {
                ids.remove()
                seen.remove(id)
            }
        }
        if (true !in batch.values) return
        for (spec in live) {
            if (batch[spec.key()] == true) offer(spec)
        }
    }

    fun clear() {
        synchronized(this) { failedByKey.clear() }
        sync(emptyList())
    }

    fun sync(live: List<ImageDemandSpec>) {
        this.live = live
        if (seen.isEmpty()) return
        val retired = HashSet(seen.keys)
        for (spec in live) {
            val mount = seen[spec.node] ?: continue
            val old = mount.spec
            if (old.generation == spec.generation && old.mountedAt == spec.mountedAt && old.url == spec.url) {
                mount.spec = spec
                retired.remove(spec.node)
            }
        }
        for (id in retired) {
            seen.remove(id)
            pending.remove(id)
        }
    }

    fun offer(spec: ImageDemandSpec): Boolean {
        if (spec.node in seen) return false
        seen[spec.node] = Mount(spec)
        pending.add(spec.node)
        return true
    }

    private fun next(): Mount? {
        while (pending.isNotEmpty()) {
            val id = pending.pollFirst()
            val mount = seen.getValue(id)
            val key = mount.spec.key()
            // Flight completion can race the cache probe. Never hold our lock while probing a flight.
            if (stillFailed(key) && synchronized(this) { failedByKey[key] != false }) return mount
            seen.remove(id)
        }
        return null
    }

    /** An action can replace another image. Wait for its scene before taking the next target. */
    fun dispatch(post: (ImageDemandSpec, (Boolean) -> Unit) -> Unit) {
        if (sending) return
        drain()
        val mount = next() ?: return
        sending = true
        post(mount.spec) { retry ->
            sending = false
            val id = mount.spec.node
            if (retry && seen[id] === mount) pending.add(id)
            dispatch(post)
        }
    }
}
