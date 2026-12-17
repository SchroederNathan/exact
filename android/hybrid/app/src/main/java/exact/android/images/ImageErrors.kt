package exact.android.images

import java.util.TreeMap
import java.util.concurrent.ConcurrentLinkedQueue

/** Workers report failed cache keys. The UI thread owns the live mounts and event delivery. */
internal class ImageErrors {
    private val failedKeys = ConcurrentLinkedQueue<ImageCacheKey>()
    private var live = emptyList<ImageDemandSpec>()
    private val seen = HashMap<Int, ImageDemandSpec>()
    private val pending = TreeMap<Int, ImageDemandSpec>()
    private var sending = false

    fun failed(keys: Collection<ImageCacheKey>) {
        failedKeys.addAll(keys)
    }

    fun drain(stillFailed: (ImageCacheKey) -> Boolean) {
        if (failedKeys.isEmpty()) return
        val failed = HashSet<ImageCacheKey>()
        while (true) {
            val key = failedKeys.poll() ?: break
            if (stillFailed(key)) failed.add(key)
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
            val old = seen[spec.node] ?: continue
            if (old.generation == spec.generation && old.mountedAt == spec.mountedAt && old.url == spec.url) {
                retired.remove(spec.node)
            }
        }
        for (id in retired) {
            seen.remove(id)
            pending.remove(id)
        }
    }

    fun offer(spec: ImageDemandSpec): Boolean {
        if (seen.putIfAbsent(spec.node, spec) != null) return false
        pending[spec.node] = spec
        return true
    }

    /** An action can replace another image. Wait for its scene before taking the next target. */
    fun dispatch(post: (ImageDemandSpec, (Boolean) -> Unit) -> Unit) {
        if (sending) return
        val target = pending.pollFirstEntry()?.value ?: return
        sending = true
        post(target) { retry ->
            sending = false
            if (retry && seen[target.node] === target) pending[target.node] = target
            dispatch(post)
        }
    }
}
