package exact.android

import android.graphics.Bitmap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A picture is decoded into a bitmap that nothing reads any more (LLP 1172.023.007 D16). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], manifest = Config.NONE)
class SpareBitmapsTest {
    private val spare = SpareBitmaps(2 * SIDE * SIDE * 4)

    @Test fun aBitmapIsUsedAgainForAPictureOfAtLeastHalfItsSize() {
        val first = spare.take(SIDE, SIDE)
        assertNotSame("It is not given back yet", first, spare.take(SIDE, SIDE))
        spare.add(first)
        assertNotSame("Too small", first, spare.take(SIDE, SIDE / 2 - 1))
        assertNotSame("Too large", first, spare.take(SIDE, SIDE + 1))
        val again = spare.take(SIDE / 2, SIDE)
        assertSame(first, again)
        assertEquals(SIDE / 2 to SIDE, again.width to again.height)
        assertNotSame("It is taken", first, spare.take(SIDE / 2, SIDE))
    }

    @Test fun aBitmapThatAndroidDrewIsNotUsedAgain() {
        val drawn = spare.take(SIDE, SIDE)
        spare.never(drawn)
        spare.add(drawn)
        assertTrue(drawn.isRecycled)
        assertNotSame(drawn, spare.take(SIDE, SIDE))
    }

    @Test fun theOldestGoWhenThereIsNoRoom() {
        val bitmaps = List(3) { spare.take(SIDE, SIDE) }
        bitmaps.forEach(spare::add)
        assertEquals(listOf(true, false, false), bitmaps.map(Bitmap::isRecycled))
        spare.clear()
        assertTrue(bitmaps.all(Bitmap::isRecycled))
        val last = spare.take(SIDE, SIDE)
        assertFalse(last.isRecycled)
    }

    private companion object {
        const val SIDE = 40
    }
}
