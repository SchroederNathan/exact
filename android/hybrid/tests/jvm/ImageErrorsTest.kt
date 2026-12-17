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
        recoveryDuringValidation()
        snapshotPreservesOnlyContinuousMounts()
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
}
