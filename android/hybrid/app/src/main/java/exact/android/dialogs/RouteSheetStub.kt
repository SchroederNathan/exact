package exact.android

import android.widget.FrameLayout

typealias RouteNode = RefreshNode
internal typealias RouteWindows = Any

internal fun ExactDialogHost.stopSheetExit() {}
internal fun ExactDialogHost.holdSheetWindow(dialog: android.app.Dialog, card: FrameLayout?) = false

internal fun ExactDialogHost.prepareSheetExit(
    page: ExactCanvasView, next: Long, generation: Int, whole: Boolean,
): (() -> Unit)? = null
internal var SceneNode.sheetLayer: Int
    get() = 0
    set(value) {}

// These references disappear from the dialog-only host at compile time.
internal const val ROUTE_SHEETS = false
internal fun projectRouteSheets(
    scene: SceneState, specs: MutableMap<Int, ExactDialogHost.DialogSpec>, order: MutableList<Int>,
) {}
internal fun newRouteCard(
    activity: ExactActivity, scene: SceneState, spec: ExactDialogHost.DialogSpec, owner: OwnerGate, handle: () -> Long,
    drain: () -> Unit, canPull: () -> Boolean, close: () -> Unit,
): FrameLayout = error("route sheets were not selected")
internal fun bindRouteCard(
    card: FrameLayout, backdrop: FrameLayout, dialog: android.app.Dialog, fresh: Boolean, update: () -> Unit,
) {}
internal fun applySheetInsets(card: FrameLayout, backdrop: android.view.View, insets: android.view.WindowInsets) {}
internal fun routeSize(card: FrameLayout, node: SceneNode, width: Int, height: Int): Pair<Int, Int>? = null
internal fun cancelSheetPull(card: FrameLayout?) {}
internal fun releaseSheetCard(card: FrameLayout?) {}
