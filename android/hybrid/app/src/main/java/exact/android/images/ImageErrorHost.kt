package exact.android.images

import exact.android.Native

/** Revalidate the queued mount and size on the owner before invoking either image handler. */
internal fun ImageStore.dispatchImageResult(
    session: Long,
    revision: Long,
    node: Int,
    generation: Int,
    kind: Int,
    nowMs: Long,
    settle: (() -> Unit) -> Unit,
    done: (Boolean) -> Unit,
) {
    val deferred = Native.hasPendingRevision(session) || !errors.canPost(node, generation, kind == IMAGE_LOAD)
    val accepted = !deferred && Native.nativeEvent(session, revision, node, generation, kind, "", nowMs)
    // Work run inside nativeEvent can invalidate an otherwise current image.
    // Avoid retrying a refusal at the same revision if that work produced no delta.
    val refused = !accepted && !deferred && !Native.hasPendingRevision(session)
    settle {
        if (refused) errors.refused(revision)
        done(!accepted)
    }
}
