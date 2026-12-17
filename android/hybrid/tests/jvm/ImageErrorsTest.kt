package exact.android

import exact.android.images.ImageDemandSpec
import exact.android.images.ImageErrors
import exact.android.images.key
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit

object ImageErrorsTest {
    private val avatar = ImageDemandSpec("assets/avatar.png", 42, 42, FIT_COVER, HTTP_PRIORITY_HIGH, 1, 3, 7)
    private val large = avatar.copy(node = 2, widthPx = 92, heightPx = 92)

    @JvmStatic
    fun main(args: Array<String>) {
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
        val nodes = ArrayList<Int>()
        var settle: ((Boolean) -> Unit)? = null

        fun flush() = errors.dispatch { spec, done ->
            check(settle == null) { "Posted two errors before settlement" }
            nodes.add(spec.node)
            settle = done
        }

        fun finish(retry: Boolean = false) {
            val done = checkNotNull(settle)
            settle = null
            done(retry)
        }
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
