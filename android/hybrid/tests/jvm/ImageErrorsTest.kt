package exact.android

import exact.android.images.AppFiles
import exact.android.images.AppImages
import exact.android.images.ImageCacheKey
import exact.android.images.ImageDemandSpec
import exact.android.images.ImageErrors
import exact.android.images.ImageStore
import exact.android.images.key
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit

object ImageErrorsTest {
    private val avatar = ImageDemandSpec("assets/avatar.png", 42, 42, FIT_COVER, HTTP_PRIORITY_HIGH, 1, 3, 7)
    private val large = avatar.copy(node = 2, widthPx = 92, heightPx = 92)

    @JvmStatic
    fun main(args: Array<String>) {
        testImageErrorDelivery()
        onlyTransportFailuresSuppressTheWholeSource()
        backoffStillAcceptsNewKeysAtCapacity()
        cancelledAppDecodeCannotReachRemount()
        recheckPriorCompletionBeforeLoading()
        recoveryOutlivesBitmapEviction()
        resizeDuringSettlement()
        recoveryDuringValidation()
        recheckBeforeOwnerPost()
        snapshotPreservesOnlyContinuousMounts()
        blockedMountDoesNotDelayEligiblePeers()
        failedWhileRebuildingScene()
        peerHidesBeforeSettlement()
        hiddenMountRetainsDeliveryUntilReplacement()
        println("ImageErrorsTest passed")
    }

    private class Posts(val errors: ImageErrors) {
        val sent = ArrayList<Pair<Int, Int>>()
        val nodes get() = sent.map { it.first }
        var settle: ((Boolean) -> Unit)? = null

        fun flush() = errors.dispatch { spec, done ->
            check(settle == null) { "Posted two errors before settlement" }
            sent.add(spec.node to spec.generation)
            settle = done
        }

        fun finish(retry: Boolean = false) {
            val done = checkNotNull(settle)
            settle = null
            done(retry)
        }
    }

    private fun testImageErrorDelivery() {
        val url = "https://cdn.example/photo.png"
        val key = ImageCacheKey(url, 64, 64, 0)
        var failed = true
        val errors = ImageErrors { failed }
        val first = ImageDemandSpec(url, 40, 40, 0, HTTP_PRIORITY_HIGH, 1, 3, 7)
        val second = first.copy(node = 2)
        val large = first.copy(node = 3, widthPx = 256, heightPx = 256)
        val posts = Posts(errors)

        errors.sync(listOf(second, first, large))
        errors.failed(listOf(key, key))
        posts.flush()
        posts.flush()
        check(posts.sent == listOf(1 to 3)) { "defer other image errors until scene settlement" }
        posts.finish()
        check(posts.sent == listOf(1 to 3, 2 to 3)) { "fan out only to the failed size" }
        posts.finish()
        val resized = first.copy(widthPx = 90, priority = HTTP_PRIORITY_NORMAL)
        errors.sync(listOf(resized, second))
        check(!errors.offer(resized)) { "Repaint repeated a cached error" }

        val renewed = first.copy(generation = 4)
        val remounted = second.copy(mountedAt = 10)
        errors.sync(listOf(renewed, remounted))
        check(errors.offer(renewed) && errors.offer(remounted)) { "fresh mounts need cached errors" }
        posts.flush()
        errors.sync(listOf(renewed.copy(url = "assets/replacement.png")))
        posts.finish(retry = true)
        check(posts.settle == null) { "superseded and removed targets must both retire" }

        errors.sync(listOf(first, second))
        errors.failed(listOf(key))
        posts.flush()
        failed = false
        posts.finish()
        check(posts.settle == null) { "a successful retry retired the queued failure" }

        errors.sync(emptyList())
        posts.sent.clear()
        failed = true
        errors.sync(listOf(first))
        errors.failed(listOf(key))
        posts.flush()
        posts.finish(retry = true)
        posts.finish()
        check(posts.sent == listOf(1 to 3, 1 to 3)) { "retry a parked result once" }
        errors.failed(listOf(key))
        errors.clear()
        posts.flush()
        check(posts.settle == null) { "shutdown discards pending results" }
    }

    private fun cancelledAppDecodeCannotReachRemount() {
        val root = Files.createTempDirectory("exact-image").toFile()
        try {
            val file = root.resolve("icon.png")
            val spec = avatar.copy(url = "app:/data/icon.png")
            val key = spec.key()
            val images = AppImages<ImageCacheKey, Byte>(AppFiles(root, root, root)) { it.url }
            file.writeBytes(byteArrayOf(1))
            fun unmountDuringDecode(success: Boolean, remount: () -> Unit) {
                val flight = ImageStore.Flight(spec.url)
                val decoding = CountDownLatch(1)
                val resume = CountDownLatch(1)
                val worker = FutureTask {
                    images.load(key, 8, { !flight.cancelled }) { bytes ->
                        decoding.countDown()
                        check(resume.await(5, TimeUnit.SECONDS))
                        if (success) bytes.first() else null
                    }
                }
                Thread(worker).start()
                try {
                    check(decoding.await(5, TimeUnit.SECONDS))
                    flight.cancel()
                    images.sync(emptySet())
                    remount()
                } finally {
                    resume.countDown()
                    worker.get(5, TimeUnit.SECONDS)
                }
            }

            unmountDuringDecode(false) {}
            check(images.wanted(key)) { "A cancelled miss suppressed the next read" }

            val errors = ImageErrors { images[it] == null }
            unmountDuringDecode(true) {
                check(file.delete())
                images.sync(setOf(spec.url))
                errors.sync(listOf(spec.copy(mountedAt = 8)))
                check(!images.load(key, 8, { true }) { error("Decoded a removed file") })
                errors.failed(listOf(key))
            }
            val posts = Posts(errors)
            posts.flush()
            check(posts.nodes == listOf(spec.node)) { "A cancelled decode hid the remounted image's failure" }
        } finally {
            root.deleteRecursively()
        }
    }

    private fun recheckPriorCompletionBeforeLoading() {
        val url = "https://cdn.example/avatar.png"
        val key = avatar.copy(url = url).key()
        val history = ImageStore.FailureHistory()
        val flights = ConcurrentHashMap<String, ImageStore.Flight>()
        val stale = ImageStore.Flight(url)
        check(!history.suppressed(key, 0))
        history.transport(url, 404, 1)
        check(!stale.reserve(flights) { !history.suppressed(key, 2) })
        check(flights.isEmpty() && !stale.addDemand(key, HTTP_PRIORITY_HIGH))

        val replacement = ImageStore.Flight(url)
        check(replacement.reserve(flights) { true })
        check(!ImageStore.Flight(url).reserve(flights) { error("Revalidated a losing reservation") })
        check(flights[url] === replacement && replacement.addDemand(key, HTTP_PRIORITY_HIGH))
    }

    private fun onlyTransportFailuresSuppressTheWholeSource() {
        val source = avatar.copy(url = "https://cdn.example/avatar.png")
        val small = source.key()
        val big = large.copy(url = source.url).key()
        val fit = source.copy(fit = FIT_NONE).key()
        val history = ImageStore.FailureHistory()
        history.decoded(source.url, setOf(big), setOf(big), asset = false, now = 0)
        check(history.suppressed(big, 4999))
        check(!history.suppressed(small, 0) && !history.suppressed(fit, 0))
        history.decoded(source.url, setOf(small), null, asset = false, now = 1)
        check(history.suppressed(big, 1) && !history.suppressed(big, 5000))
        history.decoded(source.url, setOf(big, small), setOf(big), asset = false, now = 5000)
        check(history.suppressed(big, 14999) && !history.suppressed(small, 5000))
        check(!history.suppressed(big, 15000))
        history.transport(source.url, 503, 15000)
        check(history.suppressed(big, 19999) && history.suppressed(small, 19999))
        check(!history.suppressed(fit, 20000))
        history.decoded(source.url, setOf(big), null, asset = false, now = 20000)
        history.decoded(source.url, setOf(big), setOf(big), asset = false, now = 20001)
        check(!history.suppressed(big, 25001)) { "Recovery resets the retry delay" }
        history.transport(source.url, 404, 25001)
        check(history.suppressed(fit, 999999))
        history.decoded(avatar.url, setOf(avatar.key()), setOf(avatar.key()), asset = true, now = 0)
        check(history.suppressed(avatar.key(), 999999) && !history.suppressed(large.key(), 0))
        history.clear()
        check(!history.suppressed(avatar.key(), 0) && !history.suppressed(fit, 0))
    }

    private fun backoffStillAcceptsNewKeysAtCapacity() {
        val history = ImageStore.FailureHistory()
        fun variant(index: Int) = avatar.key().copy(bucketW = index + 1)
        fun source(index: Int) = variant(index).copy(url = "https://example.com/$index")
        fun miss(index: Int) {
            val key = variant(index)
            val keys = setOf(key)
            history.decoded(key.url, keys, keys, asset = true, now = 0)
            history.transport(source(index).url, 404, 0)
        }
        repeat(1024, ::miss)
        fun suppressed(index: Int, expected: Boolean) {
            check(history.suppressed(variant(index), 1) == expected) { "bitmap $index" }
            check(history.suppressed(source(index), 1) == expected) { "source $index" }
        }
        suppressed(0, true)
        miss(1024)
        suppressed(1024, true)
        suppressed(0, true)
        suppressed(1, false)
    }

    private fun recoveryOutlivesBitmapEviction() {
        // Every cache probe misses, including the first probe after a successful retry.
        val errors = ImageErrors { true }
        val posts = Posts(errors)
        val keys = setOf(avatar.key(), large.key())
        errors.sync(listOf(avatar, large))
        errors.failed(keys)
        errors.drain()
        posts.flush()
        errors.decoded(keys, listOf(large.key()))
        errors.drain()
        posts.finish(retry = true)
        check(posts.nodes == listOf(1, 2)) { "Retry must skip the recovered size" }
        errors.decoded(keys, null)
        posts.finish(retry = true)
        check(posts.settle == null) { "Settlement raced ahead of the recovery batch" }

        errors.failed(keys)
        errors.decoded(keys, null)
        errors.failed(listOf(large.key()))
        errors.drain()
        posts.flush()
        check(posts.nodes == listOf(1, 2, 2)) { "A later failure must survive an earlier success" }
        posts.finish()
        errors.decoded(keys, null)
        errors.drain()
        check(!errors.offer(large)) { "Recovery forgot an already delivered mount" }
    }

    private fun resizeDuringSettlement() {
        val resized = large.copy(node = avatar.node)
        for (accepted in listOf(false, true)) {
            for (failed in listOf(false, true)) {
                val errors = ImageErrors { true }
                val posts = Posts(errors)
                errors.sync(listOf(avatar))
                errors.failed(listOf(avatar.key()))
                posts.flush()
                errors.decoded(setOf(resized.key()), null)
                errors.sync(listOf(resized))
                check(!errors.canPost(avatar))
                if (failed) {
                    errors.failed(listOf(resized.key()))
                    errors.drain()
                }
                posts.finish(retry = !accepted)
                val needed = failed && !accepted
                check((posts.settle != null) == needed) { "Resize carried the wrong bitmap failure" }
                if (needed) {
                    check(errors.canPost(resized))
                    posts.finish()
                }
                errors.failed(listOf(resized.key()))
                posts.flush()
                check((posts.settle != null) == (!accepted && !failed))
            }
        }
    }

    private fun recoveryDuringValidation() {
        val checking = CountDownLatch(1)
        val decoded = CountDownLatch(1)
        val errors = ImageErrors {
            checking.countDown()
            check(decoded.await(5, TimeUnit.SECONDS))
            true
        }
        errors.sync(listOf(avatar))
        errors.failed(listOf(avatar.key()))
        errors.drain()
        val worker = FutureTask {
            check(checking.await(5, TimeUnit.SECONDS))
            errors.decoded(setOf(avatar.key()), null)
            decoded.countDown()
        }
        Thread(worker).start()
        val posts = Posts(errors)
        posts.flush()
        worker.get(5, TimeUnit.SECONDS)
        check(posts.nodes.isEmpty()) { "A stale cache miss overrode the worker's success" }
    }

    private fun recheckBeforeOwnerPost() {
        val scene = SceneState()
        scene.revision = 7
        val node = scene.mount(avatar)
        val errors = ImageErrors { true }
        val posts = Posts(errors)
        fun sync() = errors.sync(listOf(avatar), scene)
        sync()
        check(errors.offer(avatar))
        posts.flush()
        errors.sync(listOf(avatar.copy()), scene)
        check(errors.canPost(avatar)) { "An unchanged demand invalidated the queued target" }
        node.inert = true
        sync()
        check(!errors.canPost(avatar)) { "The drawer opened while the owner was busy" }
        posts.finish(retry = true)
        check(posts.settle == null)
        node.inert = false
        check(sync())
        posts.flush()
        scene.revision++
        sync()
        check(!errors.canPost(avatar)) { "A queued target kept an old revision" }
        posts.finish(retry = true)
        check(errors.canPost(avatar)) { "A fresh revision should revalidate the same image" }
        errors.decoded(setOf(avatar.key()), null)
        check(!errors.canPost(avatar)) { "A queued target survived recovery and eviction" }
        errors.clear()
        posts.finish(retry = true)
        check(posts.settle == null)
    }

    private fun snapshotPreservesOnlyContinuousMounts() {
        val scene = SceneState()
        fun apply(
            rev: Long, generation: Int = 3, document: Int = 1,
            whole: Boolean = true, removed: Boolean = false, renewed: Boolean = false,
        ): Long {
            val url = avatar.url.toByteArray()
            val buf = ByteBuffer.allocate(192).order(ByteOrder.LITTLE_ENDIAN)
            buf.putLong(rev).putInt(document).put(if (whole) 1 else 0)
            buf.putInt(1).putInt(avatar.node)
            for (changed in listOf(removed, renewed)) {
                buf.putInt(if (changed) 1 else 0)
                if (changed) buf.putInt(avatar.node)
            }
            buf.putInt(1).putInt(avatar.node).put((MASK_GEOM or MASK_META_STR).toByte())
            buf.putInt(generation).put(KIND_IMAGE.toByte()).put(ROLE_IMAGE.toByte())
            buf.putInt(0).putInt(0)
            buf.putFloat(0f).putFloat(0f).putFloat(42f).putFloat(42f).put(0)
            buf.putInt(0).putInt(0).putInt(url.size).put(url).putInt(0).put(0)
            repeat(4) { buf.putInt(0) }
            scene.applyDelta(buf.array().copyOf(buf.position()))
            return scene.nodes.getValue(avatar.node).mountedAt
        }

        check(apply(7) == 7L)
        check(apply(8, whole = false) == 7L)
        check(apply(8) == 7L) { "Refreshing the same snapshot renewed an image" }
        check(apply(9) == 7L) { "A newer whole revision renewed an image" }
        check(apply(10, renewed = true) == 10L)
        check(apply(11, whole = false, renewed = true) == 11L)
        check(apply(12, whole = false, removed = true) == 12L)
        check(apply(13, removed = true) == 13L)
        check(apply(14, generation = 4) == 14L)
        check(apply(1, generation = 4, document = 2) == 1L)
    }

    private fun SceneState.mount(spec: ImageDemandSpec): SceneNode {
        val node = SceneNode(spec.node)
        node.kind = KIND_IMAGE
        node.imageUrl = spec.url
        node.generation = spec.generation
        node.mountedAt = spec.mountedAt
        nodes[node.id] = node
        return node
    }

    private fun failedWhileRebuildingScene() {
        for (replaced in listOf(false, true)) {
            val scene = SceneState().apply {
                revision = avatar.mountedAt
                generation = 2
                mount(avatar)
            }
            val errors = ImageErrors { true }
            val posts = Posts(errors)
            errors.sync(listOf(avatar), scene)
            scene.resetOnDecodeFailure()
            errors.suspendDelivery()
            errors.failed(listOf(avatar.key()))
            posts.flush()
            check(posts.nodes.isEmpty())

            val next = avatar.copy(mountedAt = 9, generation = if (replaced) 4 else 3)
            scene.revision = next.mountedAt
            scene.generation = 2
            scene.mount(next)
            check(errors.sync(listOf(next), scene) == !replaced)
            posts.flush()
            if (replaced) {
                check(posts.nodes.isEmpty())
            } else {
                check(posts.nodes == listOf(avatar.node))
                posts.finish()
                check(!errors.sync(listOf(next), scene))
            }
        }
    }

    private fun blockedMountDoesNotDelayEligiblePeers() {
        val scene = SceneState()
        val header = scene.mount(avatar).apply { opacity = 0f }
        scene.mount(large)
        val errors = ImageErrors { true }
        val posts = Posts(errors)
        val live = listOf(avatar, large)
        errors.sync(live, scene)
        errors.failed(live.map { it.key() })
        posts.flush()
        check(posts.nodes.isEmpty()) { "A scene without a revision accepted an event" }

        scene.revision = 7
        header.inert = true
        check(errors.sync(live, scene))
        posts.flush()
        check(posts.nodes == listOf(2)) { "The inert header blocked its peer" }
        posts.finish()
        header.inert = false
        header.flags = FLAG_DISABLED
        scene.revision++
        check(!errors.sync(live, scene))
        posts.flush()
        check(posts.settle == null)
        header.flags = 0
        scene.revision++
        check(errors.sync(live, scene))
        posts.flush()
        errors.refused(scene.revision)
        posts.finish(retry = true)
        check(!errors.sync(live, scene))
        posts.flush()
        check(posts.settle == null) { "A refused event immediately retried at the same revision" }
        scene.revision++
        check(errors.sync(live, scene))
        posts.flush()
        posts.finish()
        check(posts.nodes == listOf(2, 1, 1))
        check(!errors.sync(live, scene) && !errors.offer(avatar))
    }

    private fun peerHidesBeforeSettlement() {
        val scene = SceneState()
        scene.revision = 7
        val peer = large.copy(url = "assets/peer.png")
        val live = listOf(avatar, peer)
        scene.mount(avatar)
        scene.mount(peer)
        val errors = ImageErrors { true }
        val posts = Posts(errors)
        errors.sync(live, scene)
        errors.failed(listOf(avatar.key()))
        posts.flush()
        errors.failed(listOf(peer.key()))
        errors.drain()
        scene.revision++
        errors.sync(listOf(avatar), scene)
        posts.finish()
        check(posts.settle == null)
        scene.revision++
        check(errors.sync(live, scene)) { "Settlement lost a hidden peer's failure" }
        posts.flush()
        posts.finish()
        check(posts.nodes == listOf(1, 2) && !errors.sync(live, scene))
    }

    private fun hiddenMountRetainsDeliveryUntilReplacement() {
        val scene = SceneState()
        scene.revision = 7
        val node = scene.mount(avatar)
        val errors = ImageErrors { true }
        val posts = Posts(errors)
        val live = listOf(avatar)
        errors.sync(live, scene)
        errors.failed(listOf(avatar.key()))
        errors.sync(emptyList(), scene)
        posts.flush()
        check(posts.nodes.isEmpty()) { "A hidden target consumed its error" }
        check(errors.sync(live, scene)) { "Hiding before the UI drain lost a failure" }
        posts.flush()
        posts.finish()
        errors.sync(emptyList(), scene)
        errors.sync(live, scene)
        check(!errors.offer(avatar)) { "A temporary loss of demand forgot the delivered mount" }
        node.imageUrl = "assets/replacement.png"
        errors.sync(emptyList(), scene)
        node.imageUrl = avatar.url
        errors.sync(live, scene)
        check(errors.offer(avatar)) { "A hidden URL replacement kept an old delivery" }
        posts.flush()
        scene.generation++
        errors.sync(live, scene)
        posts.finish(retry = true)
        check(posts.settle == null && errors.offer(avatar)) { "A stale result entered another document" }
        scene.nodes.clear()
        errors.sync(emptyList(), scene)
        scene.mount(avatar)
        errors.sync(live, scene)
        check(errors.offer(avatar)) { "A removed node retained its former delivery" }
    }
}
