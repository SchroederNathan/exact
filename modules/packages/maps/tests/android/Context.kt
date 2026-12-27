package android.content

import android.content.res.AssetManager
import android.content.res.Resources

open class Context {
    val resources = Resources()
    val assets = AssetManager()
    fun <T> getSystemService(type: Class<T>): T = type.getDeclaredConstructor().newInstance()
}
