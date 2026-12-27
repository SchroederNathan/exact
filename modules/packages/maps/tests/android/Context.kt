package android.content

import android.content.res.AssetManager
import android.content.res.Configuration
import android.content.res.Resources

interface ComponentCallbacks {
    fun onConfigurationChanged(configuration: Configuration)
    fun onLowMemory()
}

open class Context {
    val callbacks = mutableListOf<ComponentCallbacks>()
    fun registerComponentCallbacks(callback: ComponentCallbacks) { callbacks += callback }
    fun unregisterComponentCallbacks(callback: ComponentCallbacks) { check(callbacks.remove(callback)) }
    fun getColor(id: Int) = id
    val resources = Resources()
    val assets = AssetManager()
    fun <T> getSystemService(type: Class<T>): T = type.getDeclaredConstructor().newInstance()
}
