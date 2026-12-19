package exact.android

import exact.android.images.dispatchImageResult
import exact.android.images.ImageResults
import exact.android.images.ImageStore

internal const val IMAGE_EVENTS = true

internal fun ImageStore.bindImageEvents(
    scene: SceneState,
    owner: OwnerGate,
    handle: () -> Long,
    nowMs: () -> Long,
    drain: (() -> Unit) -> Unit,
) {
    results = ImageResults(scene) { rev, node, gen, kind, settled ->
        val session = handle()
        owner.post {
            if (session == 0L || handle() != session) return@post
            dispatchImageResult(session, rev, node, gen, kind, nowMs(), drain, settled)
        }
    }
}
