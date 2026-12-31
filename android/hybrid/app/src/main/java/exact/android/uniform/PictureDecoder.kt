package exact.android

import android.graphics.Bitmap
import android.os.ParcelFileDescriptor
import android.util.Size
import exact.android.images.Decoded
import exact.android.images.decoded
import exact.android.images.keptSize
import exact.android.images.shrinkSample
import exact.android.images.shrunk
import java.io.FileDescriptor
import java.util.Collections
import java.util.WeakHashMap

/** How many bytes the bitmaps have that wait for the next pictures: a few photographs of a phone's width. */
private const val SPARE = 16 shl 20

/** The types that [DecoderNative.open] tells apart. */
private val TYPES = listOf("", "image/jpeg", "image/webp")

/**
 * Decodes pictures into bitmaps that nothing reads any more, with
 * [Android's decoder for native code](https://developer.android.com/ndk/guides/image-decoder), which Android 11 has. Java's
 * makes a bitmap for each picture, whose memory the system clears before and takes back after.
 */
internal class PictureDecoder {
    private val spare = SpareBitmaps(SPARE)

    /**
     * Decodes [bytes], or what [file] has from where it stands, for a box, as the store does with Java's decoder. It decodes
     * no more than [most] pixels where it can leave some out. Null if Java's has to.
     */
    fun decode(bytes: ByteArray?, file: FileDescriptor?, boxW: Int, boxH: Int, fit: Int, most: Int): Decoded? {
        if (!DecoderNative.isHere || bytes == null && file == null) return null
        val read = IntArray(4)
        val own = file?.let { ParcelFileDescriptor.dup(it).detachFd() } ?: -1
        val opened = DecoderNative.open(if (file == null) bytes else null, own, read)
        if (opened == 0L) return null
        val (w, h, type, opaque) = read
        val kept = if (fit and FIT_MASK != FIT_NONE && boxW > 0 && boxH > 0) keptSize(w, h, boxW, boxH) else null
        var size = Size(w, h)
        if (kept != null) size = if (TYPES[type] == "image/webp") Size(kept.first, kept.second) else {
            val sampled = DecoderNative.sampled(opened, shrinkSample(TYPES[type], w, h, kept.first, kept.second, most))
            Size((sampled ushr 32).toInt(), sampled.toInt())
        }
        val bitmap = try {
            spare.take(size.width, size.height)
        } catch (_: OutOfMemoryError) {
            null
        }
        if (!DecoderNative.decode(opened, bitmap) || bitmap == null) {
            bitmap?.let(spare::add)
            return null
        }
        bitmap.setHasAlpha(opaque == 0)
        val image = if (kept == null) bitmap else bitmap.shrunk(kept.first, kept.second, exact = false)
        return decoded(image, Size(w, h))
    }

    /** Android draws [bitmap] itself. */
    fun draws(bitmap: Bitmap) = spare.never(bitmap)

    /** Takes a bitmap that the store and the renderer are done with. */
    fun takeBack(bitmap: Bitmap) = spare.add(bitmap)

    /** Lets go of memory that only the next pictures could use. */
    fun rest() = spare.clear()
}

/** Bitmaps for the next pictures, which have at most so many bytes together. */
internal class SpareBitmaps(private val most: Int) {
    private val spare = ArrayList<Bitmap>()
    /** A canvas can still read these after all else is done with them. */
    private val drawn = Collections.newSetFromMap(WeakHashMap<Bitmap, Boolean>())

    @Synchronized fun take(width: Int, height: Int): Bitmap {
        val bytes = width * height * 4
        val at = spare.indexOfFirst { it.allocationByteCount in bytes..2 * bytes }
        if (at < 0) return Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        return spare.removeAt(at).apply { reconfigure(width, height, Bitmap.Config.ARGB_8888) }
    }

    @Synchronized fun never(bitmap: Bitmap) {
        drawn.add(bitmap)
    }

    @Synchronized fun add(bitmap: Bitmap) {
        if (bitmap.isRecycled) return
        if (!bitmap.isMutable || bitmap in drawn) return bitmap.recycle()
        spare.add(bitmap)
        while (spare.sumOf { it.allocationByteCount } > most) spare.removeAt(0).recycle()
    }

    @Synchronized fun clear() {
        spare.forEach(Bitmap::recycle)
        spare.clear()
    }
}

internal fun pictureDecoder() = PictureDecoder()
