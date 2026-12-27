package exact.android

import android.app.Activity
import android.app.Notification
import android.content.Intent
import android.os.Build
import android.util.Log
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.RemoteMessage
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import exact.modules.exact_notifications.PushService
import java.io.File
import java.util.zip.ZipFile
import kotlin.coroutines.*

/** One run of the app. [answer] is what the person says to the permission request. */
private class Watch(private val answer: Boolean? = null) {
    val android = Activity().also { it.notifications.enabled = answer == null }
    val asked = mutableListOf<String>()
    private val calls = GeneratedLocalCalls()

    fun call(name: String, arguments: ByteArray = Answer().apply { list(emptyList<Unit>(), 1) {} }.finish()): Result<ByteArray> {
        val context = ExactModuleContext(androidContext = android)
        context.permission = {
            asked.add(it)
            checkNotNull(answer).also { allowed -> android.notifications.enabled = allowed }
        }
        var result: Result<ByteArray>? = null
        val invoke = suspend { calls.invoke(context, "local/@exact/notifications", name, arguments) { _, _, _, _ -> error("view") } }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) { result = it })
        return checkNotNull(result) { "$name waits" }
    }

    /** The fields arrive in name order. */
    fun subscribe() = call("subscribePush").map { bytes ->
        Arguments(bytes).run { record(3) { Triple(option { text() }, option { text() }, text()) } }
    }
}

private fun Result<*>.denied() = exceptionOrNull() is ExactPermissionDenied

/** Android makes the service for each message, also in a process that never had an activity. */
private fun deliver(message: RemoteMessage, service: PushService = PushService().also { it.onCreate() }) =
    service.apply { onMessageReceived(message) }.notifications

private fun Notification.opens(path: String?) = tap.intent.run {
    check(data?.text == path?.let { "https://localhost$it" } && action == if (path == null) "main:dev.exact.ring" else Intent.ACTION_VIEW)
}

fun main() {
    val open = Watch()
    check(FirebaseApp.starts == 0 && FirebaseMessaging.asked == 0) { "Firebase starts before the app asks for it" }
    check(open.subscribe().getOrThrow() == Triple(null, "fcm", "first") && open.asked.isEmpty())
    check(open.android.notifications.channels.run { getValue("police").importance == 4 && getValue("default").name == "Ring" }) {
        "Firebase finds no channel for a message in the background"
    }
    FirebaseMessaging.current = "second"
    check(open.subscribe().getOrThrow().third == "second") { "a replaced token was not read" }
    open.call("unsubscribePush").getOrThrow()
    check(FirebaseMessaging.current == null)
    check(open.subscribe().isFailure) { "a phone without a token was reported as subscribed" }
    check(Log.warnings == listOf<String?>("SERVICE_NOT_AVAILABLE")) { "the log has no reason" }
    FirebaseMessaging.current = "third"

    val allowed = Watch(true)
    check(allowed.subscribe().isSuccess && allowed.asked == listOf("android.permission.POST_NOTIFICATIONS"))
    val before = FirebaseMessaging.asked
    val refused = Watch(false)
    check(refused.subscribe().denied() && refused.asked.size == 1 && FirebaseMessaging.asked == before) { "subscribed without permission" }
    Build.VERSION.SDK_INT = 32
    val earlier = Watch(true)
    check(earlier.subscribe().denied() && earlier.asked.isEmpty()) { "asked for a permission that Android 12 does not have" }
    Build.VERSION.SDK_INT = 33

    val front = deliver(
        RemoteMessage("m1", mapOf("navigate" to "/alarms/12"), RemoteMessage.Notification("Fire", "House 12", "police")),
    )
    front.shown.values.single().run {
        check(title == "Fire" && body == "House 12" && large == "House 12" && channel == "police" && leavesOnTap)
        opens("/alarms/12")
    }
    check(front.channels.getValue("police").importance == 4)

    FirebaseApp.starts = 0
    val service = PushService().also { it.onCreate() }
    val first = RemoteMessage("m2", mapOf("title" to "Police", "body" to "House 9", "channelId" to "police", "navigate" to "/alarms/9"))
    deliver(first, service).shown.values.single().run {
        check(title == "Police" && body == "House 9" && channel == "police")
        opens("/alarms/9")
    }
    check(deliver(first, service).shown.size == 1) { "a repeated message shows twice" }
    check(deliver(RemoteMessage("m3", first.data), service).shown.size == 2) { "a second message replaced the first" }

    // Two messages with one tag replace each other, as they do when Firebase posts them.
    val tagged = PushService().also { it.onCreate() }
    for (id in listOf("m4", "m5")) deliver(RemoteMessage(id, notification = RemoteMessage.Notification(id, null, tag = "duty")), tagged)
    deliver(RemoteMessage("m5b", mapOf("title" to "m5b", "tag" to "duty")), tagged)
    check(tagged.notifications.shown.run { keys.single() == "duty" && values.single().title == "m5b" }) { "a tag was ignored" }

    deliver(RemoteMessage("m6", mapOf("body" to "Shift", "channelId" to "gone", "navigate" to "https://example.org"))).shown.values.single().run {
        check(channel == "default" && title == "Ring") { "$title on $channel" }
        opens(null)
    }
    for (data in listOf(mapOf("refresh" to "1"), mapOf("title" to "", "body" to ""))) {
        check(deliver(RemoteMessage("m7", data)).shown.isEmpty()) { "a message without text was shown" }
    }

    // A tap on a message that Firebase showed starts the app with the message's data.
    check(exactPushPath { mapOf("navigate" to "/alarms/7")[it] } == "/alarms/7" && exactPushPath { "https://example.org" } == null)

    val packed = ZipFile("alarm/sounds.zip").use { zip -> zip.entries().toList().map { it.name } }
    check(packed == listOf("values_strings.arsc.flat")) { "packed $packed" }
    check(listOf("resources.jar", "ExactKeep.json", "ExactModules.json").all { File("alarm/$it").isFile }) {
        "the build drops what the libraries ask for"
    }
}
