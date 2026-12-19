package exact.android

import exact.android.images.AppFiles
import exact.android.images.AppImages
import exact.android.images.IMAGE_ERROR
import exact.android.images.IMAGE_LOAD
import exact.android.images.ImageCacheKey
import exact.android.images.ImageDelivery
import exact.android.images.ImageDemandSpec
import exact.android.images.ImageResults
import exact.android.images.ImageStore
import exact.android.images.key
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit

/** Drive UI, worker and owner turns separately so we can stop between posting and settlement. */
internal object ImageLifecycleTest {
    private val avatar = ImageDemandSpec("assets/avatar.png", 42, 42, FIT_COVER, HTTP_PRIORITY_HIGH)
        .apply { captureImageNode(1) }
    private val large = avatar.copy(widthPx = 92, heightPx = 92).apply { captureImageNode(2) }

    fun run() {
        sizesShareOnlyTheirTransport()
        backoffStillAcceptsNewKeysAtCapacity()
        recheckPriorCompletionBeforeLoading()
        snapshotPreservesOnlyContinuousMounts()
        workerBeforeCacheHit()
        ownerChecksAndRecovery()
        validateWhileWorkerRecovers()
        resizingWhileSettling()
        failureDuringSnapshotRecovery()
        hiddenPeerRetainsFailure()
        hiddenPeerRetainsCompletion()
        hiddenSourceReplacementRetiresReceipt()
        cancelledAppDecodeCannotReachRemount()
        bucketEdgesKeepTheirOwnFailures()
    }

    private class Driver(stillFailed: (ImageCacheKey) -> Boolean = { true }) {
        val scene = SceneState().apply { revision = 7; generation = 2 }
        private var posted: ImageDelivery? = null
        private var settle: ((Boolean) -> Unit)? = null
        val results = ImageResults(scene, stillFailed) { image, done ->
            check(posted == null) { "Concurrent image posts" }
            posted = image
            settle = done
        }

        fun mount(spec: ImageDemandSpec, generation: Int = 3): SceneNode {
            val node = SceneNode(spec.nodeId)
            node.kind = KIND_IMAGE
            node.generation = generation
            node.mountedAt = scene.revision
            node.imageUrl = spec.url
            scene.nodes[node.id] = node
            return node
        }

        fun sync(vararg specs: ImageDemandSpec) = results.sync(specs.toList())

        fun fail(vararg specs: ImageDemandSpec) {
            val keys = specs.mapTo(HashSet()) { it.key() }
            results.complete(keys, keys)
        }

        fun expect(spec: ImageDemandSpec, event: Int = IMAGE_ERROR): ImageDelivery {
            results.flush()
            val image = checkNotNull(posted) { "Lost delivery for $spec" }
            check(image.id == spec.nodeId && image.key == spec.key() && image.kind == event)
            check(image.revision == scene.revision && results.canPost(image))
            return image
        }

        fun quiet() {
            results.flush()
            check(posted == null) { "Unexpected delivery to node " + posted?.id }
        }

        fun finish(retry: Boolean = false) {
            val done = checkNotNull(settle)
            posted = null
            settle = null
            done(retry)
        }
    }

    private fun workerBeforeCacheHit() = with(Driver()) {
        val peer = avatar.copy().apply { captureImageNode(2) }
        mount(avatar)
        val node = mount(peer)
        sync(avatar, peer)
        fail(avatar)
        results.cached(peer, false)
        expect(avatar)
        finish()
        expect(peer)
        finish()
        scene.revision++
        node.mountedAt++
        sync(avatar, peer)
        fail(peer)
        node.imageUrl = "assets/replaced.png"
        quiet()
    }

    private fun ownerChecksAndRecovery() = with(Driver()) {
        val node = mount(avatar)
        sync(avatar)
        fail(avatar)
        val first = expect(avatar)
        sync(avatar)
        check(results.canPost(first))
        node.inert = true
        sync(avatar)
        check(!results.canPost(first))
        finish(retry = true)
        quiet()
        node.inert = false
        check(sync(avatar))
        val next = expect(avatar)
        scene.revision++
        sync(avatar)
        check(!results.canPost(next))
        finish(retry = true)
        val refused = expect(avatar)
        results.refused(refused)
        finish(retry = true)
        check(!sync(avatar))
        quiet()
        scene.revision++
        check(sync(avatar))
        val recovered = expect(avatar)
        results.complete(setOf(avatar.key()), null)
        check(!results.canPost(recovered)) { "Recovery outlives eviction" }
        finish(retry = true)
        expect(avatar, IMAGE_LOAD)
        results.clear()
        finish(retry = true)
        quiet()
    }

    private fun validateWhileWorkerRecovers() {
        val checking = CountDownLatch(1)
        val decoded = CountDownLatch(1)
        val driver = Driver {
            checking.countDown()
            check(decoded.await(5, TimeUnit.SECONDS))
            true
        }
        with(driver) {
            mount(avatar)
            sync(avatar)
            fail(avatar)
            val worker = FutureTask {
                check(checking.await(5, TimeUnit.SECONDS))
                results.complete(setOf(avatar.key()), null)
                decoded.countDown()
            }
            Thread(worker).start()
            quiet()
            worker.get(5, TimeUnit.SECONDS)
            expect(avatar, IMAGE_LOAD)
            finish()
            quiet()
        }
    }

    private fun resizingWhileSettling() {
        for (change in listOf(large, avatar.copy(fit = FIT_CONTAIN))) {
            resizeWhileSettling(change.copy().apply { captureImageNode(avatar.nodeId) })
        }
    }

    private fun resizeWhileSettling(resized: ImageDemandSpec) {
        for (accepted in listOf(false, true)) for (loaded in listOf(false, true)) with(Driver()) {
            mount(avatar)
            sync(avatar)
            fail(avatar)
            val original = expect(avatar)
            sync(resized)
            check(!results.canPost(original))
            val keys = setOf(avatar.key(), resized.key())
            results.complete(keys, if (loaded) setOf(avatar.key()) else setOf(resized.key()))
            finish(retry = !accepted)
            if (!accepted) {
                expect(resized, if (loaded) IMAGE_LOAD else IMAGE_ERROR)
                finish()
            }
            sync(avatar)
            fail(avatar)
            quiet()
        }
    }

    private fun failureDuringSnapshotRecovery() {
        for (replaced in listOf(false, true)) with(Driver()) {
            mount(avatar)
            sync(avatar)
            results.suspendDelivery()
            scene.resetOnDecodeFailure()
            fail(avatar)
            sync()
            quiet()
            scene.revision = 9
            scene.generation = 2
            mount(avatar, generation = if (replaced) 4 else 3)
            check(sync(avatar) == !replaced)
            if (!replaced) {
                expect(avatar)
                finish()
            }
            quiet()
        }
    }

    private fun hiddenPeerRetainsFailure() = with(Driver()) {
        mount(avatar)
        val peer = mount(large)
        sync(avatar, large)
        fail(avatar)
        expect(avatar)
        fail(large)
        scene.revision++
        sync(avatar)
        finish()
        quiet()
        check(sync(avatar, large))
        expect(large)
        finish()
        sync(avatar)
        sync(avatar, large)
        fail(large)
        quiet()
        scene.revision++
        peer.mountedAt = scene.revision
        sync(avatar, large)
        fail(large)
        val retired = expect(large)
        scene.generation++
        sync(avatar, large)
        check(!results.canPost(retired))
        finish(retry = true)
        quiet()
    }

    // A dialog closes after both mounts ask for one bitmap. Its peer keeps the
    // flight alive. Reopening cannot depend on a second cache hit after eviction.
    private fun hiddenPeerRetainsCompletion() {
        val peer = avatar.copy().apply { captureImageNode(2) }
        for (loaded in listOf(false, true)) with(Driver()) {
            mount(avatar)
            mount(peer)
            sync(avatar, peer)
            scene.revision++
            sync(avatar)
            val keys = setOf(avatar.key())
            results.complete(keys, if (loaded) null else keys)
            val event = if (loaded) IMAGE_LOAD else IMAGE_ERROR
            expect(avatar, event)
            finish()
            quiet()
            scene.revision++
            check(sync(avatar, peer)) { "A hidden peer lost its worker result" }
            expect(peer, event)
            finish()
            sync(avatar, peer)
            results.complete(keys, null)
            quiet()
        }
    }

    private fun hiddenSourceReplacementRetiresReceipt() = with(Driver()) {
        val node = mount(avatar)
        sync(avatar)
        fail(avatar)
        expect(avatar)
        finish()
        sync()
        scene.revision++
        node.imageUrl = "assets/other.png"
        sync()
        node.imageUrl = avatar.url
        sync(avatar)
        fail(avatar)
        expect(avatar)
        finish()
        scene.nodes.clear()
        sync()
        mount(avatar)
        sync(avatar)
        fail(avatar)
        expect(avatar)
        finish()
        quiet()
    }

    private fun bucketEdgesKeepTheirOwnFailures() {
        val edge = avatar.copy(widthPx = 64, heightPx = 32)
        val small = edge.key()
        check(small.bucketW == 64 && small.bucketH == 32)
        check(edge.copy(widthPx = 33, heightPx = 0).key() == small)
        check(edge.copy(widthPx = 65).key() == small.copy(bucketW = 96))
        check(edge.copy(heightPx = 33).key() == small.copy(bucketH = 64))
        check(edge.copy(widthPx = Int.MAX_VALUE).key() == small.copy(bucketW = 2048))
        val natural = edge.copy(fit = FIT_NONE).key()
        check(natural.bucketW == 0 && natural.bucketH == 0)
        check(natural == large.copy(fit = FIT_NONE).key())
        val history = ImageStore.FailureHistory()
        history.decoded(small.url, setOf(small), setOf(small), asset = true, now = 0)
        check(history.suppressed(small, 1))
        check(!history.suppressed(edge.copy(widthPx = 65).key(), 1))
        check(!history.suppressed(edge.copy(heightPx = 33).key(), 1))
        check(!history.suppressed(natural, 1))
    }

    private fun cancelledAppDecodeCannotReachRemount() {
        val root = Files.createTempDirectory("exact-image").toFile()
        try {
            val file = root.resolve("icon.png")
            val spec = avatar.copy(url = "app:/data/icon.png").apply { captureImageNode(avatar.nodeId) }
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

            val driver = Driver { images[it] == null }
            unmountDuringDecode(true) {
                check(file.delete())
                images.sync(setOf(spec.url))
                driver.mount(spec)
                driver.sync(spec)
                check(!images.load(key, 8, { true }) { error("Decoded a removed file") })
                driver.fail(spec)
            }
            driver.expect(spec)
            driver.finish()
            driver.quiet()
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

    private fun sizesShareOnlyTheirTransport() {
        val source = avatar.copy(url = "https://cdn.example/avatar.png")
        val small = source.key()
        val big = large.copy(url = source.url).key()
        val fit = source.copy(fit = FIT_CONTAIN).key()
        check(fit.bucketW == small.bucketW && fit.bucketH == small.bucketH && fit != small)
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

    private fun snapshotPreservesOnlyContinuousMounts() {
        val scene = SceneState()
        fun apply(
            rev: Long, generation: Int = 3, document: Int = 1,
            whole: Boolean = true, removed: Boolean = false, renewed: Boolean = false,
        ): Long {
            val url = avatar.url.toByteArray()
            val buf = ByteBuffer.allocate(192).order(ByteOrder.LITTLE_ENDIAN)
            buf.putLong(rev).putInt(document).put(if (whole) 1 else 0)
            buf.putInt(1).putInt(avatar.nodeId)
            for (changed in listOf(removed, renewed)) {
                buf.putInt(if (changed) 1 else 0)
                if (changed) buf.putInt(avatar.nodeId)
            }
            buf.putInt(1).putInt(avatar.nodeId).put((MASK_GEOM or MASK_META_STR).toByte())
            buf.putInt(generation).put(KIND_IMAGE.toByte()).put(ROLE_IMAGE.toByte())
            buf.putInt(0).putInt(0)
            buf.putFloat(0f).putFloat(0f).putFloat(42f).putFloat(42f).put(0)
            buf.putInt(0).putInt(0).putInt(url.size).put(url).putInt(0).put(0)
            repeat(4) { buf.putInt(0) }
            scene.applyDelta(buf.array().copyOf(buf.position()))
            return scene.nodes.getValue(avatar.nodeId).mountedAt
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
}
