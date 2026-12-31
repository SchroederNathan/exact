package exact.modules.exact_media

import android.app.Activity
import android.hardware.camera2.CameraManager
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaMuxer
import android.os.Handler
import exact.android.ExactCallFailure
import exact.android.ExactModuleContext
import exact.android.app.Answer
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

// The recorder and the codec double see the same monotonic clock.
internal object System {
    var now = 0L
    fun nanoTime() = now
}

fun main() {
    val cases = listOf(
        "queued", "closed", "instant", "dry", "normal", "opening", "small",
        "slow", "gap", "early", "sleep", "large", "unavailable", "inactive", "late",
    )
    val failures = cases.mapNotNull { name -> runCatching { take(name) }.exceptionOrNull()?.let { "$name $it" } }
    check(failures.isEmpty()) { failures }
    liveMute()
    val second = 1_000_000_000L
    val gate = MovieSound()
    fun packet(start: Long?, expected: Int) {
        val samples = ShortArray(480) { 42 }
        gate.silence(samples, samples.size, start)
        check(samples.all { it.toInt() == expected }) { "Unexpected sample at $start ns" }
    }

    // Deliver the whole take after unmute, including packets across both boundaries.
    gate.setMuted(true, second)
    gate.setMuted(true, second + 1)
    gate.setMuted(false, 2 * second)
    packet(null, 0)
    packet(second / 2, 42)
    // On the emulator an AAC tail extended 79 ms past the last enabled PCM.
    packet(second - 80_000_000, 0)
    packet(second - 1, 0)
    packet(second + second / 2, 0)
    packet(2 * second - 1, 0)
    packet(2 * second, 42)
    packet(second, 0)
    packet(null, 0)
    packet(3 * second, 42)

    val live = MovieSound()
    val tail = ShortArray(480) { 42 }
    check(!live.silence(tail, tail.size, second - 80_000_000, second - 1))
    live.setMuted(true, second)
    check(live.silence(tail, tail.size, second - 80_000_000, second + 20_000_000))
    check(tail.all { it.toInt() == 0 })

    val quiet = MovieSound()
    quiet.setMuted(true, 0)
    val samples = ShortArray(480) { 42 }
    quiet.silence(samples, samples.size, 0)
    check(samples.all { it.toInt() == 0 })
}

private fun <T> launch(block: suspend () -> T): () -> Result<T> {
    var answer: Result<T>? = null
    block.startCoroutine(Continuation(EmptyCoroutineContext) { answer = it })
    return { checkNotNull(answer) }
}

private fun take(case: String) {
    System.now = 1_000_000_000L
    android.os.SystemClock.elapsedNs = System.now + 3_600_000_000_000L
    AudioRecord.dry = case == "dry"
    val activity = Activity()
    activity.granted.addAll(listOf("android.permission.CAMERA", "android.permission.RECORD_AUDIO"))
    val context = ExactModuleContext(androidContext = activity)
    val provider = VideoProvider()
    CameraManager.ready = case != "opening"
    MediaCodec.slow = case == "slow"
    MediaCodec.earlyAudio = case == "early"
    MediaCodec.gap = if (case == "gap") 15_000_000L else 0L
    MediaCodec.capacity = if (case in listOf("small", "gap", "slow")) 256 else 2048
    MediaCodec.shift = if (case == "sleep") 3_600_000_000L else 0L
    AudioRecord.minimum = if (case == "large") 400_000 else 1
    AudioRecord.available = case != "unavailable"
    fun mute() = launch { provider.setVideoRecordingMuted(context, true) }()
    fun refused() = check((mute().exceptionOrNull() as? ExactCallFailure)?.code == "NotRecording")
    try {
        if (case == "inactive") return refused()
        fun start() = launch { provider.startVideoRecording(context, null, null, null, null, 40) }
        if (case == "queued") {
            val queue = mutableListOf<Runnable>()
            Handler.mainQueue = queue
            Handler(android.os.Looper.getMainLooper()).post { start() }
            val muted = launch { provider.setVideoRecordingMuted(context, true) }
            while (queue.isNotEmpty()) queue.removeAt(0).run()
            muted().getOrThrow()
        } else {
            val started = start()
            if (!CameraManager.ready) {
                mute().getOrThrow()
                val device = checkNotNull(CameraManager.last)
                device.callback.onOpened(device)
            }
            if (!AudioRecord.available) {
                check((started().exceptionOrNull() as? ExactCallFailure)?.code == "Unavailable")
                return
            }
            started().getOrThrow()
        }
        if (case == "closed") {
            provider.close()
            return refused()
        }
        if (case != "instant") System.now += 200_000_000
        if (MediaCodec.earlyAudio) Handler.timers.entries.single { it.value == 10L }.key.run()
        if (case != "instant") Handler.timers.entries.single { it.value == 40L }.key.run()
        if (case == "late") refused()
        launch { provider.stopVideoRecording(context) }().getOrThrow()
        check(MediaMuxer.tracks.size == 2)
        if (case == "instant") {
            check(MediaCodec.pcm.size == 48)
            check(MediaMuxer.tracks.values.all { it.last() == 1_000L })
            return
        }
        if (case == "dry") check(35_000L in MediaMuxer.tracks.getValue("video/avc"))
        for (times in MediaMuxer.tracks.values) check(times.first() == 0L && times.last() == 40_000L)
        check(MediaCodec.pcm.size == 1920)
        MediaCodec.pcm.forEachIndexed { index, sample ->
            val quiet = when (case) {
                "queued", "opening" -> true
                "dry" -> index >= 1024
                "gap" -> index < 720
                else -> false
            }
            check(sample.toInt() == if (quiet) 0 else 42) { "Unexpected sample at $index" }
        }
    } finally {
        Handler.mainQueue = null
        provider.close()
        Handler.timers.clear()
        activity.cacheDir.deleteRecursively()
    }
}

private fun liveMute() {
    val app = App()
    fun mute(value: Boolean) {
        val args = Answer().apply { list(listOf(Unit), 1) { record(1) { boolean(value) } } }
        checkNotNull(app.call("setVideoRecordingMuted", args.finish())()).getOrThrow()
    }
    try {
        checkNotNull(app.start(lasts = 40.0)()).getOrThrow()
        mute(true)
        System.now += 21_000_000
        mute(false)
        System.now += 19_000_000
        app.stop().getOrThrow()
        check(MediaCodec.pcm.size == 1920)
        check(MediaCodec.pcm.take(1024).all { it.toInt() == 0 })
        check(MediaCodec.pcm.drop(1024).all { it.toInt() == 42 })
    } finally {
        app.calls.close()
        app.context.close()
        app.activity.cacheDir.deleteRecursively()
    }
}
