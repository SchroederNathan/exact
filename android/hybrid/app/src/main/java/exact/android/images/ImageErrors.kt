package exact.android.images

import java.util.TreeSet
import java.util.concurrent.ConcurrentLinkedQueue

/** Workers report failed cache keys. The UI thread owns the live mounts and event delivery. */
internal class ImageErrors(private val stillFailed: (ImageCacheKey) -> Boolean) {
    private class Mount(var spec: ImageDemandSpec)

    private val failedKeys = ConcurrentLinkedQueue<ImageCacheKey>()
    private var live = emptyList<ImageDemandSpec>()
    private val seen = HashMap<Int, Mount>()
    private val pending = TreeSet<Int>()
    private var sending = false

    fun failed(keys: Collection<ImageCacheKey>) {
        failedKeys.addAll(keys)
    }

    fun drain() {
        if (failedKeys.isEmpty()) return
        val failed = HashSet<ImageCacheKey>()
        while (true) {
            val key = failedKeys.poll() ?: break
            failed.add(key)
        }
        for (spec in live) {
            if (spec.key() in failed) offer(spec)
        }
    }

    fun clear() {
        failedKeys.clear()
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
            if (stillFailed(mount.spec.key())) return mount
            seen.remove(id)
        }
        return null
    }

    /** An action can replace another image. Wait for its scene before taking the next target. */
    fun dispatch(post: (ImageDemandSpec, (Boolean) -> Unit) -> Unit) {
        if (sending) return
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
