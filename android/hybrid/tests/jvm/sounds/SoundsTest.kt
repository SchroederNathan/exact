package exact.android

import android.media.AudioManager
import android.os.Handler
import android.util.Log

/** One window's player, its thread and a stand-in for the library. The session is `playback`. */
private class Window {
    val activity = ExactActivity()

    init {
        Handler.reset()
        Log.lines.clear()
        AudioManager.holder = null
        AudioManager.refuses = false
        SoundNative.hits = 0
        SoundNative.kind = 1
        SoundNative.counted = 0
        SoundOutput.live = 0
        SoundOutput.opened = 0
        SoundOutput.starts = 0
        SoundOutput.streaming = false
        SoundOutput.voices = 0
        SoundOutput.refuses = false
        activity.onCreate(null)
        activity.onStart()
    }

    /** A turn of the owner in which the app asks for this many hits. */
    fun turn(hits: Int) {
        SoundNative.hits = hits
        activity.drainSounds(1)
    }

    fun hit() {
        turn(1)
        Handler.drain()
    }

    fun focus(change: Int) {
        AudioManager.holder!!.listener.onAudioFocusChange(change)
        Handler.drain()
    }
}

private fun expect(name: String, voices: Int, streaming: Boolean, focus: Boolean) {
    val found = Triple(SoundOutput.voices, SoundOutput.streaming, AudioManager.holder != null)
    check(found == Triple(voices, streaming, focus)) { "$name: found $found" }
}

fun main() {
    fastOutput()
    resumeOutput()
    // Whatever takes the output away, both voices end at once, the engine hears of it with the next
    // turn, and nothing sounds before a new hit.
    val losses: List<Pair<String, Window.() -> Unit>> = listOf(
        "device" to { SoundOutput.failed = true; Handler.advance(250) },
        "focus" to { focus(AudioManager.AUDIOFOCUS_LOSS) },
        "call" to { focus(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT); focus(AudioManager.AUDIOFOCUS_GAIN) },
        "background" to { activity.onStop(); Handler.drain(); activity.onStart() },
    )
    for ((name, lose) in losses) {
        val window = Window()
        window.turn(2)
        Handler.drain()
        expect("$name, before", 2, streaming = true, focus = true)
        window.lose()
        expect(name, 0, streaming = false, focus = false)
        Handler.advance(10_000)
        check(SoundOutput.starts == 1) { "$name: the stream opened without a hit" }
        window.turn(0)
        check(SoundNative.counted == 0) { "$name: the engine still counts the voices" }
        window.hit()
        expect("$name, after", 1, streaming = true, focus = true)
        check(SoundNative.counted == 1)
    }

    // Android lowers the volume by itself.
    Window().run {
        hit()
        focus(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK)
        focus(AudioManager.AUDIOFOCUS_GAIN)
        expect("duck", 1, streaming = true, focus = true)
    }

    // No hit sounds during a call, and the player goes on waiting for the focus.
    Window().run {
        hit()
        focus(AudioManager.AUDIOFOCUS_LOSS_TRANSIENT)
        hit()
        expect("during a call", 0, streaming = false, focus = true)
        turn(0)
        check(SoundNative.counted == 0)
        focus(AudioManager.AUDIOFOCUS_GAIN)
        hit()
        expect("after a call", 1, streaming = true, focus = true)
    }

    // The turns that wait behind a hit when the output fails are lost with it, in one attempt.
    val refusals: List<Pair<String, (Boolean) -> Unit>> = listOf(
        "start" to { SoundOutput.refuses = it },
        "focus" to { AudioManager.refuses = it },
    )
    for ((name, refuse) in refusals) Window().run {
        refuse(true)
        repeat(3) { turn(1) }
        Handler.drain()
        Handler.advance(10_000)
        expect("refused $name", 0, streaming = false, focus = false)
        check(SoundOutput.starts == if (name == "start") 1 else 0) { "$name: ${SoundOutput.starts} attempts" }
        check(Log.lines.size == 1) { "$name: ${Log.lines}" }
        turn(0)
        check(SoundNative.counted == 0)
        refuse(false)
        hit()
        expect("$name again", 1, streaming = true, focus = true)
    }

    // A hit that still waits for the thread when the app leaves does not sound after the return.
    Window().run {
        hit()
        turn(1)
        activity.onStop()
        activity.onStart()
        turn(1)
        check(SoundNative.counted == 1)
        Handler.drain()
        expect("a quick return", 1, streaming = true, focus = true)
        activity.onStop()
        hit()
        expect("hidden", 0, streaming = false, focus = false)
    }

    // The stream closes 5 s after the last voice, and the focus goes back as soon as it ends.
    Window().run {
        hit()
        Handler.advance(20_000)
        expect("a long voice", 1, streaming = true, focus = true)
        SoundOutput.voices = 0
        Handler.advance(4_900)
        expect("quiet", 0, streaming = true, focus = false)
        hit()
        SoundOutput.voices = 0
        Handler.advance(4_900)
        check(SoundOutput.streaming) { "the quiet before a hit counts" }
        Handler.advance(600)
        expect("idle", 0, streaming = false, focus = false)
        hit()
        expect("after idling", 1, streaming = true, focus = true)
        check(SoundOutput.starts == 2 && SoundOutput.opened == 1)
    }

    // A loop opens the stream as any hit does.
    Window().run {
        SoundNative.kind = 4
        hit()
        expect("a loop", 1, streaming = true, focus = true)
    }

    // A window without a sound never loads the library, and no call follows its close.
    Window().run {
        turn(0)
        activity.onStop()
        activity.onDestroy()
        Handler.drain()
        check(SoundOutput.opened == 0) { "loaded for nothing" }
    }
    Window().run {
        hit()
        turn(1)
        activity.onStop()
        activity.onDestroy()
        hit()
        Handler.advance(10_000)
        check(SoundOutput.live == 0L && SoundOutput.opened == 1 && SoundOutput.starts == 1)
    }
    println("SoundsTest passed")
}

private fun fastOutput() {
    val live = android.media.AudioTrack.live
    for (stop in listOf("background", "pause", "route", "idle", "close", "equal", "worse", "unknown", "early")) {
        Window().run {
            SoundOutput.latency = 94000
            hit()
            Handler.advance(250)
            check(live.isEmpty())
            activity.onResume()
            Handler.drain()
            Handler.advance(750)
            check(live == listOf(1)) { "expected low latency first, got $live" }
            Handler.advance(59)
            check(live == listOf(1))
            if (stop == "early") {
                activity.onPause()
                Handler.drain()
            } else {
                Handler.advance(1)
                check(live == listOf(1, 2))
                check(SoundOutput.starts == 2)
                SoundOutput.latency = when (stop) {
                    "equal" -> 94000
                    "worse" -> 160000
                    "unknown" -> -1
                    else -> 32000
                }
                Handler.advance(1500)
                if (stop in listOf("equal", "worse", "unknown")) {
                    check(SoundOutput.starts == 3)
                } else {
                    check(live == listOf(1, 2))
                    when (stop) {
                        "background" -> {
                            activity.onPause()
                            Handler.drain()
                            activity.onStop()
                            Handler.drain()
                            check(SoundOutput.starts == 2) { "reopened before stop" }
                        }
                        "pause" -> activity.onPause()
                        "route" -> SoundOutput.disconnected = true
                        "idle" -> SoundOutput.voices = 0
                        "close" -> activity.onDestroy()
                    }
                    Handler.drain()
                }
            }
            Handler.advance(if (stop == "idle") 5500 else 500)
            check(live.isEmpty()) { "$stop left $live" }
            SoundOutput.disconnected = false
        }
    }
    Window().run {
        SoundOutput.latency = 0
        activity.onResume()
        hit()
        Handler.advance(2000)
        check(live.isEmpty() && SoundOutput.starts == 1)
    }
}

private fun resumeOutput() {
    for (polls in listOf(0, 2, 7)) Window().run {
        activity.onResume()
        SoundOutput.latency = 94000
        if (polls != 0) hit()
        Handler.advance(250L * minOf(polls, 3))
        SoundOutput.latency = 32000
        if (polls == 7) Handler.advance(1000)
        activity.onPause()
        Handler.drain()
        activity.onResume()
        hit()
        if (polls == 7) {
            Handler.advance(250)
            check(SoundOutput.starts == 3)
        }
        fun sample(us: Int) {
            SoundOutput.latency = us
            Handler.advance(250)
        }
        sample(20000)
        sample(94000)
        check(android.media.AudioTrack.live.isEmpty())
        sample(180000)
        Handler.advance(60)
        check(android.media.AudioTrack.live == listOf(1, 2)) { "no trial after $polls polls" }
        sample(32000)
        sample(25000)
        sample(200000)
        check("fastSound beforeUs=94000 afterUs=32000" in Log.lines) { Log.lines }
        activity.onDestroy()
        Handler.drain()
    }
}
