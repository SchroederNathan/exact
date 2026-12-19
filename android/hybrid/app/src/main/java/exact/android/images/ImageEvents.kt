package exact.android

import exact.android.images.ImageDemandSpec
import exact.android.images.ImageResults
import exact.android.images.ImageStore

internal const val IMAGE_EVENTS = true

internal fun ImageDemandSpec.captureImageNode(id: Int) {
    nodeId = id
}

internal fun ImageStore.suspendImageEvents() = results?.suspendDelivery()

internal fun ImageStore.bindImageEvents(
    scene: SceneState,
    owner: OwnerGate,
    handle: () -> Long,
    nowMs: () -> Long,
    drain: (() -> Unit) -> Unit,
) {
    results = ImageResults(scene, ::stillFailed) { image, settled ->
        val receiver = checkNotNull(results)
        val session = handle()
        owner.post {
            if (session == 0L || handle() != session) return@post
            val deferred = Native.hasPendingRevision(session) || !receiver.canPost(image)
            val accepted = !deferred && Native.nativeEvent(
                session, image.revision, image.id, image.generation, image.kind, "", nowMs(),
            )
            // A timer inside nativeEvent may have produced pending work. Retry after that
            // drain even when projection will leave the displayed revision unchanged.
            val refused = !accepted && !deferred && !Native.hasPendingRevision(session)
            drain {
                if (refused) receiver.refused(image)
                settled(!accepted)
            }
        }
    }
}
