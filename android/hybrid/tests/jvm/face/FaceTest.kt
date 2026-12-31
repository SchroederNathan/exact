package exact.local.face_tracking

import android.app.Activity
import android.os.Looper
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

fun main() {
    val activity = Activity()
    val context = ExactModuleContext(activity)
    val main = Looper.getMainLooper()
    val camera = activity.manager
    val answers = mutableListOf<Boolean>()
    var allowed = false
    var prompts = 0
    context.permissions = { names ->
        check(names == setOf("android.permission.CAMERA"))
        prompts++
        names.associateWith { allowed }
    }
    fun start() {
        ::startFaceTracking.startCoroutine(context, Continuation(EmptyCoroutineContext) {
            answers.add(it.getOrThrow())
        })
    }
    fun stop() {
        var done = false
        ::stopFaceTracking.startCoroutine(context, Continuation(EmptyCoroutineContext) {
            it.getOrThrow()
            done = true
        })
        main.drain()
        check(done)
    }

    // Direct Kotlin callers can overlap. Contract presses pass through the presentation gate first.
    camera.cameraIdList = arrayOf("front")
    start()
    start()
    main.drain()
    check(prompts == 1 && answers == listOf(false, false))
    check(activity.callbacks.isEmpty() && camera.devices.isEmpty())
    answers.clear()
    allowed = true
    camera.cameraIdList = arrayOf("rear")
    start()
    main.drain()
    check(!answers.single() && camera.devices.isEmpty())
    camera.cameraIdList += "front"
    for (end in listOf("stop", "home", "close")) {
        answers.clear()
        activity.samples.clear()
        start()
        main.drain()
        check(answers.single() && activity.samples == listOf(0.6f))
        val device = camera.devices.last()
        start()
        main.drain()
        check(answers == listOf(true, true) && camera.devices.last() === device)
        when (end) {
            "stop" -> stop()
            "home" -> activity.callbacks.single().onActivityStopped(activity)
            "close" -> context.close()
        }
        main.drain()
        check(device.closed && device.reader.closed && activity.callbacks.isEmpty())
        check(activity.samples == listOf(0.6f, null))
    }
    println("FaceTest passed")
}
