package android.content.res

import android.util.DisplayMetrics
import java.io.ByteArrayInputStream
import java.io.FileNotFoundException
import java.io.InputStream

class Resources {
    val displayMetrics = DisplayMetrics()
    val configuration = Configuration()
}

class Configuration {
    companion object {
        const val UI_MODE_NIGHT_MASK = 0x30
        const val UI_MODE_NIGHT_YES = 0x20
        var mode = 0x11
    }

    @JvmField val uiMode = mode
}

/** The pictures of an app. The bytes of a file are its width and height. */
class AssetManager {
    private val names = listOf("shop", "on").map { "app_assets/$it" + "@2x.png" }
    fun open(name: String): InputStream =
        if (name in names) ByteArrayInputStream(byteArrayOf(80, 120)) else throw FileNotFoundException(name)
}
