package exact.local.speech

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.speech.SpeechRecognizer
import exact.android.ExactMicrophone
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

private fun <T> run(body: suspend () -> T): () -> T {
    var reply: Result<T>? = null
    body.startCoroutine(Continuation(EmptyCoroutineContext) {
        check(reply == null)
        reply = it
    })
    Handler.drain()
    return { checkNotNull(reply).getOrThrow() }
}

fun main() {
    val activity = Activity()
    val session = ExactModuleContext()
    var allowed = false
    fun call() = ExactModuleContext(androidContext = activity, session = session).apply {
        permissions = {
            check(it == setOf("android.permission.RECORD_AUDIO"))
            it.associateWith { allowed }
        }
    }
    fun start(local: Boolean? = null) = run { startListening(call(), "en-US", local) }()
    fun availability(local: Boolean? = null) = run { speechAvailability(call(), "en-US", local) }()
    fun stop() = run { stopListening(call()) }
    lateinit var timer: Runnable
    Handler.onTimer = { task, ms ->
        check(ms == 5000L)
        timer = task
        true
    }
    check(availability() == "unavailable")
    SpeechRecognizer.offline = true
    check(availability() == "available" && availability(true) == "available")
    check(!start())
    check(SpeechRecognizer.devices.isEmpty())
    allowed = true
    lateinit var permission: Continuation<Map<String, Boolean>>
    val waiting = call().apply { permissions = { suspendCoroutine { permission = it } } }
    val cancelled = run { startListening(waiting, "en-US", null) }
    check(!start())
    check(stop()() == "")
    permission.resume(mapOf("android.permission.RECORD_AUDIO" to true))
    check(!cancelled() && SpeechRecognizer.devices.isEmpty())

    val input = session.service(ExactMicrophone::class.java) { ExactMicrophone() }
    val scorer = Any()
    check(input.acquire(scorer))
    check(!start())
    input.release(scorer)
    check(start())
    check(!input.acquire(scorer))
    check(!start())
    val first = SpeechRecognizer.devices.single()
    first.listener.onPartialResults(Bundle("play"))
    val words = stop()
    val again = stop()
    check(first.stopping && !first.destroyed)
    first.listener.onResults(Bundle("play again", "play a game"))
    check(first.destroyed && words() == "play again")

    check(again() == "play again")
    check(input.acquire(scorer))
    input.release(scorer)
    Build.VERSION.SDK_INT = 29
    check(!start())
    SpeechRecognizer.available = true
    check(availability() == "available" && availability(true) == "unavailable")
    check(!start(local = true))
    check(start())
    val second = SpeechRecognizer.devices.last()
    timer.run()
    first.listener.onResults(Bundle("late"))
    check(!second.destroyed)
    second.listener.onError(7)
    check(second.destroyed && stop()() == "")

    check(start())
    val third = SpeechRecognizer.devices.last()
    third.listener.onPartialResults(Bundle("repeat"))
    val partial = stop()
    timer.run()
    check(third.destroyed && partial() == "repeat")
    check(start())
    val fourth = SpeechRecognizer.devices.last()
    fourth.listener.onResults(Bundle("slower"))
    check(fourth.destroyed && stop()() == "slower")

    check(start())
    activity.observer!!.onActivityPaused(activity)
    check(SpeechRecognizer.devices.last().destroyed && activity.observer == null)
    check(start())
    session.close()
    Handler.drain()
    check(SpeechRecognizer.devices.last().destroyed && activity.observer == null)
    println("RecognitionTest passed")
}
