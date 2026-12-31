package exact.android

import android.app.Activity
import android.graphics.Bitmap
import exact.android.images.ImageStore
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** The renderer has the pictures of a list's rows when these come back into the scene (LLP 1172.023.007 D17). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], manifest = Config.NONE, qualifiers = "mdpi")
class KnownPicturesTest {
    private val forgotten = ArrayList<String>()
    private val known = KnownPictures { forgotten.add(it) }
    private val names = (0..200).map { "$it" }

    /** What the server says of how long a picture may be used. */
    private var control = "max-age=600"
    private val asked = ArrayList<String>()
    private val ready = LinkedBlockingQueue<Unit>()
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val photo = ByteArrayOutputStream().also {
        Bitmap.createBitmap(SIDE, SIDE, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
    }.toByteArray()
    private val transport = HttpTransport(object : HttpBackend {
        override fun execute(
            method: String, url: String, headers: List<Pair<String, String>>, body: ByteArray,
            maxBytes: Int, priority: Int, onDone: (HttpReply) -> Unit,
        ): HttpCallHandle {
            synchronized(asked) { asked.add(url) }
            onDone(HttpReply(200, listOf("Cache-Control" to control), photo))
            return object : HttpCallHandle {
                override fun cancel() {}
            }
        }
    }, false)
    private val store = ImageStore(activity, activity.assets, transport, { it }) { ready.add(Unit) }

    @After fun close() {
        store.shutdown()
        transport.shutdown()
    }

    private fun url(name: Any) = "https://images.example.test/$name.png"

    /** Shows only these pictures, each as large as the screen, until all have arrived. */
    private fun show(vararg shown: Any): Set<String> {
        val scene = SceneState()
        shown.forEachIndexed { at, name ->
            scene.nodes[at + 1] = SceneNode(at + 1).apply {
                kind = KIND_IMAGE
                width = SIDE.toFloat()
                height = SIDE.toFloat()
                imageUrl = url(name)
            }
            scene.imageNodesByUrl[url(name)] = linkedSetOf(at + 1)
        }
        scene.revision = ++revision
        do {
            syncSceneImageDemands(scene, store, 1f, SIDE.toFloat(), SIDE.toFloat())
            store.drainReadyUrls(ArrayList())
        } while (ready.poll(1, TimeUnit.SECONDS) != null)
        return scene.imageNodesByUrl.keys
    }
    private var revision = 0L

    @Test fun aPictureThatComesBackIsStillKnown() {
        known.add("a", 300)
        known.add("b", 300)
        known.sync(setOf("b")) { true }
        known.sync(setOf("a", "b")) { true }
        assertTrue(known.has("a", 300))
        assertFalse("A larger one is another", known.has("a", 301))
        assertEquals(emptyList<String>(), forgotten)
    }

    @Test fun thoseThatLeftFirstAreForgottenFirst() {
        for (name in names) known.add(name, 1)
        known.sync(names.drop(2).toSet()) { true }
        known.sync(names.drop(2).toSet() + "0") { true }
        known.sync(setOf("5")) { true }
        assertEquals("200 have left", emptyList<String>(), forgotten)
        known.sync(emptySet()) { true }
        assertEquals("It left before the others", listOf("1"), forgotten)
        assertFalse(known.has("1", 1))
        assertTrue(known.has("0", 1))
    }

    @Test fun aSystemWithoutMemoryHasThoseThatLeftForgotten() {
        for (name in names.take(3)) known.add(name, 1)
        known.sync(setOf("1")) { true }
        known.trim()
        assertEquals(setOf("0", "2"), forgotten.toSet())
        assertTrue(known.has("1", 1))
    }

    @Test fun aPictureThatCanBeAnotherIsForgottenAsItLeaves() {
        val rules = listOf("max-age=600", "no-cache", "max-age=600, must-revalidate", "no-store")
        for ((name, rule) in rules.withIndex()) {
            control = rule
            show(name)
            known.add(url(name), SIDE)
        }
        known.sync(emptySet(), store::stays)
        assertEquals(setOf(1, 2, 3).map(::url).toSet(), forgotten.toSet())
        assertTrue(known.has(url(0), SIDE))
    }

    /** So 200 pictures with all of their pixels take no more memory than those of one page. */
    @Test fun theStoreCountsThePixelsOfThoseThatLeft() {
        for (name in names.take(12)) {
            val scene = show(name)
            known.sync(scene, store::stays)
            store.evicted { known.lose(it) }
            known.add(url(name), SIDE)
        }
        assertEquals(emptyList<String>(), forgotten)
        val room = 2 * (Runtime.getRuntime().maxMemory() / 8).coerceIn(12L shl 20, 32L shl 20)
        val held = names.take(12).filter { known.has(url(it), SIDE) }
        assertTrue("$held", held.size * SIDE * SIDE * 4L <= room && held.last() == "11")
        assertEquals("Each was asked for once", 12, asked.size)
    }

    @Test fun theStoreLetsGoOfPixelsThatTheRendererHas() {
        fun pixels(): Bitmap? {
            var pixels: Bitmap? = null
            store.looking { pixels = store.getUnlessGiven(url("a"), SIDE, SIDE, 0, asks = false) }
            return pixels
        }
        show("a")
        assertNotNull(pixels())
        store.give(url("a"))
        assertNull(pixels())
    }

    private companion object {
        const val SIDE = 1440
    }
}
