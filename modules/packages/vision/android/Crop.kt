package exact.modules.exact_vision

import android.graphics.Bitmap
import exact.android.ExactModuleContext

internal suspend fun cropImage(context: ExactModuleContext, image: String, crop: VisionBox): String =
    context.reader().read(context) {
        val copies = context.copies()
        val bitmap = context.withPicture(image) { fd, _ -> region(fd, crop) }
        try {
            copies.save(context, "png") { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        } finally {
            bitmap.recycle()
        }
    }
