package exact.modules.exact_vision

import android.content.res.AssetFileDescriptor
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.SharedMemory
import android.system.Os

internal fun decode(fd: java.io.FileDescriptor, size: Long, header: ImageDecoder.OnHeaderDecodedListener): Bitmap {
    if (Build.VERSION.SDK_INT >= 31) {
        val source = ImageDecoder.createSource {
            AssetFileDescriptor(ParcelFileDescriptor.dup(fd), 0, size)
        }
        return ImageDecoder.decodeBitmap(source, header)
    }
    // A 50 MiB snapshot can exceed the app heap on Android 10 and 11.
    SharedMemory.create("picture", size.toInt()).use { memory ->
        val bytes = memory.mapReadWrite()
        try {
            while (bytes.hasRemaining()) {
                if (Os.read(fd, bytes) <= 0) throw invalid()
            }
            bytes.flip()
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(bytes), header)
        } finally {
            SharedMemory.unmap(bytes)
        }
    }
}
