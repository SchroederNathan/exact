package exact.android

import exact.android.images.ImageDemandSpec
import exact.android.images.ImageErrors
import exact.android.images.key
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
}
