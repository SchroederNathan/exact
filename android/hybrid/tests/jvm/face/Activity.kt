package android.app

import android.hardware.camera2.CameraManager

class Activity : android.content.Context() {
    val samples = mutableListOf<Float?>()
    val manager = CameraManager()
    val windowManager = WindowManager()
    val callbacks = mutableSetOf<Application.ActivityLifecycleCallbacks>()
    fun registerActivityLifecycleCallbacks(callback: Application.ActivityLifecycleCallbacks) {
        check(callbacks.add(callback))
    }
    fun unregisterActivityLifecycleCallbacks(callback: Application.ActivityLifecycleCallbacks) {
        check(callbacks.remove(callback))
    }
    fun checkSelfPermission(name: String) = -1
    fun <T> getSystemService(type: Class<T>) = type.cast(manager)
}

class WindowManager {
    val defaultDisplay = Display()
}

class Display {
    val rotation = 0
}
