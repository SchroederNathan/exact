import CoreGraphics
import ObjectiveC
import QuartzCore
import UIKit

private final class RowRasterAssocKey {
  static let token = RowRasterAssocKey()
}

/// Session-owned off-main list-row raster coordinator (`P12`, `LLP 1238.000`, `LLP 1250.002`).
/// Attached to `SessionView` via associated object so non-list apps carry 0 stored properties (`P9`).
final class RowRasterHost {
  struct ActiveTile {
    let key: RowRasterKey
    let nodeGeneration: UInt32
    let isOpaque: Bool
    let view: RasterRowHostView
    let subtree: [UInt32]
    let decodedImages: [UInt32: RowRasterDecodedAsset]
  }

  private struct PendingRow {
    let scrollId: UInt32
    let frame: CGRect
    let nodeGeneration: UInt32
    let subtree: [UInt32]
    var captured: CapturedRow?

    init(scrollId: UInt32, node: ExactSceneNode, captured: CapturedRow) {
      self.scrollId = scrollId
      frame = node.frame
      nodeGeneration = node.generation
      subtree = captured.subtree
      self.captured = captured
    }
  }

  private weak var owner: SessionView?
  let shelf: RowRasterShelf
  private let renderCache = RowRasterRenderCache()
  private let queue: DispatchQueue
  var activeTiles: [UInt32: ActiveTile] = [:]
  private var accessElements: [UInt32: (generation: UInt32, element: UIAccessibilityElement)] = [:]
  private var pendingOffscreenRows: [UInt32: PendingRow] = [:]
  var deferredAssetRepaints: [UInt32: (scrollId: UInt32, nodeGeneration: UInt32)] = [:]
  private var inFlightTokens: [UInt32: RasterCancelToken] = [:]
  struct WarmTicket {
    let generation: UInt32
    let request: RowRasterPendingAsset
    let key: NSString
    let ticket: UUID
  }
  var warmingAssets: [UInt32: [UInt32: WarmTicket]] = [:]
  var warmDecodedImages: [UInt32: [UInt32: RowRasterDecodedAsset]] = [:]
  var reportedNaturalSizes: [UInt32: RowRasterPendingAsset] = [:]
  private var activeScrollers: Set<UInt32> = []
  private var lastScrollSample: [UInt32: (y: CGFloat, t: CFTimeInterval, vel: CGFloat)] = [:]
  private var viewPool: [RasterRowHostView] = []
  private var scrollerViewPool: [UInt32: [RasterRowHostView]] = [:]
  private var batchingTiles = false
  private var orderChanged = false
  private var lastTraitSignature: Int = 0
  private var memoryObserver: NSObjectProtocol?

  /// Bitmask of scene side tables admitted by `RowRasterPainter` (`LLP 1250.002` D1/D3),
  /// derived from the active generated `SceneTable` enum (`P15`).
  private static let allowedTableMask: UInt64 =
    (1 << SceneTable.node.rawValue) | (1 << SceneTable.text.rawValue)
    | (1 << SceneTable.label.rawValue) | (1 << SceneTable.authored.rawValue)
    | (1 << SceneTable.font.rawValue) | (1 << SceneTable.site.rawValue)
    | (1 << SceneTable.paint.rawValue) | (1 << SceneTable.textcolour.rawValue)
    | (1 << SceneTable.textstyle.rawValue) | rowRasterHeadingTableMask(Snapshot.self)
  private static let imageTableMask: UInt64 = rowRasterImageTableMask()
  private static let slopBit: UInt64 = 1 << SceneTable.slop.rawValue
  private static let clipRectBit: UInt64 = 1 << SceneTable.cliprect.rawValue
  private static let paintOrderBit: UInt64 = 1 << SceneTable.paintorder.rawValue
  private static let paintBit: UInt64 = 1 << SceneTable.paint.rawValue
  private static let textColourBit: UInt64 = 1 << SceneTable.textcolour.rawValue
  private static let textStyleBit: UInt64 = 1 << SceneTable.textstyle.rawValue

  private static let disqualifiedFlags: UInt32 =
    SceneFlag.editable | SceneFlag.focusable | SceneFlag.scrolls
    | SceneFlag.nativeHover | SceneFlag.authoredInert

  private init(owner: SessionView) {
    self.owner = owner
    let screen = owner.window?.windowScene?.screen ?? UIScreen.main
    let screenWidth = screen.bounds.width
    let screenHeight = screen.bounds.height
    let screenScale = max(1, screen.scale)
    // Size the tile shelf for ~4.5× the device's full-screen pixel area so a 3×-viewport
    // mounted window of 2× tiles + in-flight lookahead never hits `.refusedPinnedBudget`
    // (on a 12.9" iPad Pro @2x, 3× viewport is ~67 MiB -> 96 MiB budget; phones stay 32 MiB).
    let screenBytes = Int(ceil(screenWidth * screenScale) * ceil(screenHeight * screenScale)) * 4
    let budget = max(32 * 1024 * 1024, min(96 * 1024 * 1024, (screenBytes * 9) / 2))
    self.shelf = RowRasterShelf(sessionId: owner.identity, maxBytes: budget)
    coordinateImageDecodedBudget(
      owner, limitBytes: screenWidth >= 700 ? 64 * 1024 * 1024 : 28 * 1024 * 1024)
    self.queue = DispatchQueue(
      label: "exact.row-raster.\(owner.identity)",
      qos: .userInteractive,
      attributes: .concurrent
    )
    self.memoryObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.didReceiveMemoryWarningNotification,
      object: nil,
      queue: .main
    ) { [weak self] _ in
      guard let self else { return }
      self.shelf.handleMemoryWarning()
      self.renderCache.clear()
      if let owner = self.owner { trimImageDecodedCache(owner, to: 0) }
    }
  }

  deinit {
    if let memoryObserver { NotificationCenter.default.removeObserver(memoryObserver) }
    shelf.teardown()
  }

  private static func assocKey() -> UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(RowRasterAssocKey.token).toOpaque())
  }

  static func attached(to view: SessionView) -> RowRasterHost? {
    objc_getAssociatedObject(view, assocKey()) as? RowRasterHost
  }

  static func ensure(on view: SessionView) -> RowRasterHost {
    if let existing = attached(to: view) { return existing }
    let host = RowRasterHost(owner: view)
    objc_setAssociatedObject(view, assocKey(), host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return host
  }

  static func detach(from view: SessionView) {
    guard let host = attached(to: view) else { return }
    host.teardown()
    objc_setAssociatedObject(view, assocKey(), nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  static func setScrollerActive(_ view: SessionView, scrollId: UInt32, active: Bool) {
    guard let host = attached(to: view) else { return }
    if active {
      host.activeScrollers.insert(scrollId)
    } else {
      host.activeScrollers.remove(scrollId)
    }
    let anyActive = !host.activeScrollers.isEmpty
    host.shelf.isScrolling = anyActive
    if !anyActive {
      host.shelf.trimRestingTo(targetBytes: host.shelf.maxBytes / 4)
      host.upgradeDraftTilesIfNeeded(view: view)
      if !host.deferredAssetRepaints.isEmpty,
        let scroll = view.views[scrollId] as? UIScrollView
      {
        host.flushDeferredAssetRepaints(view: view, scroll: scroll)
      }
    }
  }

  /// Use scroll velocity to materialize deferred rows as they approach the viewport.
  static func materializeApproachingRows(
    _ view: SessionView, scroll: UIScrollView, at now: CFTimeInterval = CACurrentMediaTime()
  ) {
    guard let host = attached(to: view) else { return }
    let sid = UInt32(clamping: scroll.tag)
    let y = scroll.contentOffset.y
    if let prev = host.lastScrollSample[sid] {
      let dt = now - prev.t
      if dt > 0.0005 && dt < 0.25 {
        let dy = abs(y - prev.y)
        let instVel = dy / CGFloat(dt)
        let smoothVel =
          dy < max(400, scroll.bounds.height * 2.5)
          ? (prev.vel * 0.5 + instVel * 0.5)
          : 0
        host.lastScrollSample[sid] = (y, now, smoothVel)
      } else {
        host.lastScrollSample[sid] = (y, now, 0)
      }
    } else {
      host.lastScrollSample[sid] = (y, now, 0)
    }
    // Keep shelf aware of programmatic scrolling too (`isDragging`/`isDecelerating` are false
    // for CADisplayLink drivers, so mark scrolling true while velocity > 0).
    let moving = (host.lastScrollSample[sid]?.vel ?? 0) > 100
    if moving && !host.shelf.isScrolling {
      host.shelf.isScrolling = true
    }
    if !host.deferredAssetRepaints.isEmpty {
      host.flushDeferredAssetRepaints(view: view, scroll: scroll)
    }
    if !host.warmingAssets.isEmpty {
      host.rebalanceWarmAssetPriorities(view: view, scroll: scroll)
    }
    guard !host.pendingOffscreenRows.isEmpty else { return }
    host.materializeApproaching(view: view, scroll: scroll)
  }

  func currentScrollVelocity(_ scrollId: UInt32) -> CGFloat {
    guard let sample = lastScrollSample[scrollId], CACurrentMediaTime() - sample.t < 0.15 else {
      return 0
    }
    return sample.vel
  }

  private func isExtremeScrollVelocity(_ scrollId: UInt32) -> Bool {
    currentScrollVelocity(scrollId) >= 20_000
  }

  private func draftKey(for snap: RowRasterSnapshot) -> RowRasterKey {
    RowRasterKey(
      contentDigest: snap.key.contentDigest,
      envEpoch: snap.key.envEpoch,
      widthPx: Self.clampedPixelDimension(snap.sizePt.width),
      heightPx: Self.clampedPixelDimension(snap.sizePt.height)
    )
  }

  private static func clampedPixelDimension(_ value: CGFloat) -> Int32 {
    guard value.isFinite, value > 0 else { return 0 }
    let rounded = ceil(value)
    guard rounded <= CGFloat(Int32.max) else { return 0 }
    return Int32(rounded)
  }

  private func installCapturedTile(
    rowId: UInt32, nodeGeneration: UInt32, snapshotKey: RowRasterKey, image: CGImage,
    scale: CGFloat, captured: CapturedRow, view: SessionView, scene: Snapshot, warmAssets: Bool
  ) {
    installTile(
      rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: snapshotKey,
      isOpaque: captured.snapshot.isOpaque, image: image, scale: scale, subtree: captured.subtree,
      hitRects: captured.hitRects, decodedImages: captured.decodedImages, view: view, scene: scene)
    if warmAssets {
      scheduleAssetWarm(
        rowId: rowId, nodeGeneration: nodeGeneration, pendingAssets: captured.pendingAssets,
        view: view)
    }
  }

  private func renderOrCached(
    _ snap: RowRasterSnapshot, fast: Bool
  ) -> (image: CGImage, scale: CGFloat, key: RowRasterKey, fromCache: Bool)? {
    if let cached = shelf.cachedImage(for: snap.key) {
      return (cached, snap.scale, snap.key, true)
    }
    if fast && snap.scale > 1.0 {
      let lowKey = draftKey(for: snap)
      let lowSnap = RowRasterSnapshot(
        key: lowKey, sizePt: snap.sizePt, scale: 1.0, isOpaque: snap.isOpaque, items: snap.items)
      guard let img = RowRasterPainter.render(lowSnap, cache: renderCache) else { return nil }
      return (img, 1.0, lowKey, false)
    }
    guard let img = RowRasterPainter.render(snap, cache: renderCache) else { return nil }
    return (img, snap.scale, snap.key, false)
  }

  private func upgradeDraftTilesIfNeeded(view: SessionView) {
    guard let scene = view.snapshot else { return }
    let targetScale = currentScale(view)
    guard targetScale > 1.0 else { return }
    for (rowId, tile) in activeTiles where tile.view.layer.contentsScale < targetScale {
      guard let rowNode = scene.node(rowId),
        let captured = captureRowIfEligible(
          rowId: rowId, rowNode: rowNode, view: view, snapshot: scene, scale: targetScale)
      else { continue }
      if let cached = shelf.cachedImage(for: captured.snapshot.key) {
        installCapturedTile(
          rowId: rowId, nodeGeneration: rowNode.generation, snapshotKey: captured.snapshot.key,
          image: cached, scale: targetScale, captured: captured, view: view, scene: scene,
          warmAssets: true)
      } else {
        _ = enqueueRaster(rowId: rowId, nodeGeneration: rowNode.generation, captured: captured)
      }
    }
  }

  static func refreshTraits(_ view: SessionView) {
    guard let host = attached(to: view), host.syncTraitEnvironment(view) else { return }
    guard let scene = view.snapshot else { return }
    let scale = host.currentScale(view)
    for rowId in Array(host.activeTiles.keys) {
      guard let rowNode = scene.node(rowId),
        let captured = host.captureRowIfEligible(
          rowId: rowId, rowNode: rowNode, view: view, snapshot: scene, scale: scale),
        let image = RowRasterPainter.render(captured.snapshot, cache: host.renderCache)
      else {
        host.restoreNativeRow(rowId, view: view, scene: scene)
        continue
      }
      host.shelf.storeRendered(key: captured.snapshot.key, image: image)
      host.installCapturedTile(
        rowId: rowId, nodeGeneration: rowNode.generation, snapshotKey: captured.snapshot.key,
        image: image, scale: scale, captured: captured, view: view, scene: scene, warmAssets: true)
    }
    host.materializeVisible(view: view, scene: scene)
  }

  static func prepareApply(
    _ view: SessionView,
    snapshot: Snapshot,
    touched: inout Set<UInt32>,
    gates: inout Set<UInt32>,
    geometry: inout [UInt32],
    replaced: inout [UInt32],
    reordered: inout [UInt32],
    moved: inout [UInt32],
    removed: [UInt32]
  ) {
    let host = ensure(on: view)
    host.batchingTiles = true
    let (skipped, restored) = host.prepareApply(
      view: view, snapshot: snapshot, touched: touched, moved: moved, removed: removed)
    host.batchingTiles = false
    if !reordered.isEmpty || !replaced.isEmpty || !restored.isEmpty { host.orderChanged = true }
    // A surviving row can retire an old tile and claim a new one in this revision.
    if !restored.isEmpty {
      touched.formUnion(restored)
      gates.formUnion(restored)
      geometry.append(contentsOf: restored)
      replaced.append(contentsOf: restored)
    }
    if !skipped.isEmpty {
      touched.subtract(skipped)
      gates.subtract(skipped)
      geometry.removeAll { skipped.contains($0) }
      replaced.removeAll { skipped.contains($0) }
      reordered.removeAll { skipped.contains($0) }
      moved.removeAll { skipped.contains($0) }
    }
  }

  static func finishApply(_ view: SessionView, snapshot: Snapshot) {
    guard let host = attached(to: view) else { return }
    host.repositionActiveTiles(view: view, snapshot: snapshot)
    host.materializeVisible(view: view, scene: snapshot)
  }

  // UIKit can query an element after releasing the array that exposed it.
  @MainActor func accessElement(_ node: ExactSceneNode, _ parent: UIView) -> UIAccessibilityElement
  {
    if let held = accessElements[node.node], held.generation == node.generation {
      held.element.accessibilityContainer = parent
      return held.element
    }
    let element = UIAccessibilityElement(accessibilityContainer: parent)
    accessElements[node.node] = (node.generation, element)
    return element
  }

  private func teardown() {
    if let memoryObserver {
      NotificationCenter.default.removeObserver(memoryObserver)
      self.memoryObserver = nil
    }
    for (_, tile) in activeTiles {
      tile.view.clearForReuse()
      tile.view.removeFromSuperview()
    }
    activeTiles.removeAll()
    pendingOffscreenRows.removeAll()
    deferredAssetRepaints.removeAll()
    warmDecodedImages.removeAll()
    reportedNaturalSizes.removeAll()
    for token in inFlightTokens.values { token.cancel() }
    inFlightTokens.removeAll()
    if let owner {
      for rowId in Array(warmingAssets.keys) { cancelWarmAssets(rowId, view: owner) }
    }
    warmingAssets.removeAll()
    activeScrollers.removeAll()
    lastScrollSample.removeAll()
    for views in scrollerViewPool.values {
      for v in views {
        v.clearForReuse()
        v.removeFromSuperview()
      }
    }
    scrollerViewPool.removeAll()
    viewPool.removeAll()
    renderCache.clear()
    shelf.teardown()
  }

  private func syncTraitEnvironment(_ view: SessionView) -> Bool {
    let traits = view.traitCollection
    let style = traits.userInterfaceStyle.rawValue
    let content = traits.preferredContentSizeCategory.rawValue
    let scale = Int((currentScale(view) * 100).rounded())
    var h = Hasher()
    h.combine(style)
    h.combine(content)
    h.combine(scale)
    h.combine(traits.legibilityWeight.rawValue)
    h.combine(traits.accessibilityContrast.rawValue)
    h.combine(traits.layoutDirection.rawValue)
    h.combine(traits.displayGamut.rawValue)
    let sig = h.finalize()
    let changed = lastTraitSignature != 0 && lastTraitSignature != sig
    if changed {
      shelf.advanceEnvironmentEpoch()
      renderCache.clear()
      deferredAssetRepaints.removeAll()
      for token in inFlightTokens.values { token.cancel() }
      inFlightTokens.removeAll()
      for rowId in pendingOffscreenRows.keys { pendingOffscreenRows[rowId]?.captured = nil }
    }
    lastTraitSignature = sig
    return changed
  }

  func currentScale(_ view: SessionView) -> CGFloat {
    max(1, view.window?.windowScene?.screen.scale ?? UIScreen.main.scale)
  }

  private func renderBatchParallel(
    _ snapshots: [RowRasterSnapshot],
    fastVelocity: Bool
  ) -> [CGImage?] {
    let count = snapshots.count
    let cache = renderCache
    let imgs = UnsafeMutablePointer<CGImage?>.allocate(capacity: count)
    imgs.initialize(repeating: nil, count: count)
    defer {
      imgs.deinitialize(count: count)
      imgs.deallocate()
    }
    DispatchQueue.concurrentPerform(iterations: count) { i in
      let snap = snapshots[i]
      if fastVelocity && snap.scale > 1.0 {
        let lowSnap = RowRasterSnapshot(
          key: draftKey(for: snap), sizePt: snap.sizePt, scale: 1.0,
          isOpaque: snap.isOpaque, items: snap.items)
        imgs[i] = RowRasterPainter.render(lowSnap, cache: cache)
      } else {
        imgs[i] = RowRasterPainter.render(snap, cache: cache)
      }
    }
    return (0..<count).map { imgs[$0] }
  }

  // A taller viewport can expose deferred rows without a scroll callback.
  private func materializeVisible(view: SessionView, scene: Snapshot) {
    guard !pendingOffscreenRows.isEmpty else { return }
    var visible: [UInt32: [UInt32]] = [:]
    for (rowId, pending) in pendingOffscreenRows {
      guard let scroll = view.views[pending.scrollId] as? UIScrollView,
        scroll.bounds.intersects(pending.frame)
      else { continue }
      visible[pending.scrollId, default: []].append(rowId)
    }
    for (scrollId, rows) in visible {
      materialize(rows, scrollId: scrollId, view: view, scene: scene)
    }
  }

  private func materializeApproaching(view: SessionView, scroll: UIScrollView) {
    guard let scene = view.snapshot else { return }
    let scrollId = UInt32(clamping: scroll.tag)
    let port = scroll.bounds.height
    guard port > 0 else { return }
    let vel = currentScrollVelocity(scrollId)
    let guardBand: CGFloat = max(48, min(1200, vel * 0.025))
    let visMin = scroll.contentOffset.y - guardBand
    let visMax = scroll.contentOffset.y + port + guardBand
    var urgent: [UInt32] = []
    for (rowId, pending) in pendingOffscreenRows where pending.scrollId == scrollId {
      if pending.frame.maxY >= visMin && pending.frame.minY <= visMax {
        urgent.append(rowId)
      }
    }
    materialize(urgent, scrollId: scrollId, view: view, scene: scene)
  }

  private func materialize(
    _ urgent: [UInt32], scrollId: UInt32, view: SessionView, scene: Snapshot
  ) {
    guard !urgent.isEmpty else { return }
    let fast = isExtremeScrollVelocity(scrollId)
    var batch: [(rowId: UInt32, generation: UInt32, captured: CapturedRow)] = []
    for rowId in urgent {
      guard let pending = pendingOffscreenRows[rowId], let node = scene.node(rowId),
        node.generation == pending.nodeGeneration, scene.parent(rowId) == Int64(scrollId)
      else { continue }
      guard
        let captured = pending.captured
          ?? captureRowIfEligible(
            rowId: rowId, rowNode: node, view: view, snapshot: scene, scale: currentScale(view))
      else {
        restoreNativeRow(rowId, view: view, scene: scene)
        continue
      }
      inFlightTokens.removeValue(forKey: rowId)?.cancel()
      let snap = captured.snapshot
      if let cached = shelf.cachedImage(for: snap.key) {
        installCapturedTile(
          rowId: rowId, nodeGeneration: node.generation, snapshotKey: snap.key, image: cached,
          scale: snap.scale, captured: captured, view: view, scene: scene,
          warmAssets: !captured.pendingAssets.isEmpty)
      } else {
        batch.append((rowId, node.generation, captured))
      }
    }
    guard !batch.isEmpty else { return }
    batchingTiles = true
    defer {
      batchingTiles = false
      if let scroll = view.views[scrollId] {
        orderTiles(scrollId, scroll, view: view, scene: scene)
      }
    }
    if batch.count == 1 {
      let (rowId, generation, captured) = batch[0]
      guard let rendered = renderOrCached(captured.snapshot, fast: fast) else {
        return restoreNativeRow(rowId, view: view, scene: scene)
      }
      if !rendered.fromCache && rendered.scale == captured.snapshot.scale {
        shelf.storeRendered(key: captured.snapshot.key, image: rendered.image)
      }
      installCapturedTile(
        rowId: rowId, nodeGeneration: generation, snapshotKey: rendered.key,
        image: rendered.image, scale: rendered.scale, captured: captured, view: view,
        scene: scene, warmAssets: rendered.scale == captured.snapshot.scale)
      return
    }
    let images = renderBatchParallel(batch.map { $0.captured.snapshot }, fastVelocity: fast)
    for (index, item) in batch.enumerated() {
      guard let image = images[index] else {
        restoreNativeRow(item.rowId, view: view, scene: scene)
        continue
      }
      let snap = item.captured.snapshot
      let draft = fast && snap.scale > 1.0
      if !draft { shelf.storeRendered(key: snap.key, image: image) }
      installCapturedTile(
        rowId: item.rowId, nodeGeneration: item.generation,
        snapshotKey: draft ? draftKey(for: snap) : snap.key,
        image: image, scale: draft ? 1.0 : snap.scale, captured: item.captured,
        view: view, scene: scene, warmAssets: !draft)
    }
  }

  func isFarOffscreen(rowFrame: CGRect, scroll: UIScrollView?) -> Bool {
    guard let scroll, scroll.bounds.height > 0 else { return false }
    let port = scroll.bounds.height
    let safeMargin: CGFloat = 16
    let visMin = scroll.contentOffset.y - safeMargin
    let visMax = scroll.contentOffset.y + port + safeMargin
    return rowFrame.maxY < visMin || rowFrame.minY > visMax
  }

  private func prepareApply(
    view: SessionView,
    snapshot: Snapshot,
    touched: Set<UInt32>,
    moved: [UInt32],
    removed: [UInt32]
  ) -> (skipped: Set<UInt32>, restored: [UInt32]) {
    let envChanged = syncTraitEnvironment(view)
    var skipped = Set<UInt32>()
    var restored: [UInt32] = []

    // A moved subtree can leave its scroll view without a presentation change.
    let displaced = Set(removed).union(moved)
    for id in moved { inFlightTokens.removeValue(forKey: id)?.cancel() }
    if !accessElements.isEmpty && snapshot.header.whole != 0 {
      accessElements = accessElements.filter {
        snapshot.node($0.key)?.generation == $0.value.generation
      }
    }
    for (rowId, tile) in activeTiles {
      if scrollOwner(rowId, in: snapshot) == nil || !displaced.isDisjoint(with: tile.subtree) {
        let oldSubtree = retireTile(rowId)
        for id in oldSubtree where snapshot.node(id) != nil { restored.append(id) }
      }
    }
    if !pendingOffscreenRows.isEmpty {
      for (rowId, pending) in Array(pendingOffscreenRows) {
        if scrollOwner(rowId, in: snapshot) != pending.scrollId
          || !displaced.isDisjoint(with: pending.subtree)
        {
          for id in retireTile(rowId) where snapshot.node(id) != nil { restored.append(id) }
        }
      }
    }
    // Keep hidden pooled tiles cleaned up when a scroll view leaves the scene.
    for (sid, views) in Array(scrollerViewPool) where view.views[sid] == nil {
      for v in views {
        v.clearForReuse()
        v.removeFromSuperview()
      }
      scrollerViewPool.removeValue(forKey: sid)
    }
    for rowId in removed {
      accessElements.removeValue(forKey: rowId)
      inFlightTokens.removeValue(forKey: rowId)?.cancel()
      cancelWarmAssets(rowId, view: view)
      warmDecodedImages.removeValue(forKey: rowId)
      reportedNaturalSizes.removeValue(forKey: rowId)
    }

    // Native descendants were removed when the row was deferred. Drop the work and
    // its pixels outside the prefetch window, but keep the row locatable on return.
    if !pendingOffscreenRows.isEmpty {
      for (rowId, pending) in Array(pendingOffscreenRows) {
        if let scroll = view.views[pending.scrollId] as? UIScrollView, scroll.bounds.height > 0 {
          let port = scroll.bounds.height
          let keepLo = scroll.contentOffset.y - port * 2.5
          let keepHi = scroll.contentOffset.y + port * 3.5
          if pending.captured != nil && (pending.frame.maxY < keepLo || pending.frame.minY > keepHi)
          {
            pendingOffscreenRows[rowId]?.captured = nil
            inFlightTokens.removeValue(forKey: rowId)?.cancel()
            cancelWarmAssets(rowId, view: view)
          }
        }
      }
    }

    var candidateRows = Set<UInt32>()
    var rowMemo: [UInt32: UInt32] = [:]
    rowMemo.reserveCapacity(min(touched.count, 1024))
    for id in moved.isEmpty ? touched : touched.union(moved) {
      if let rowId = enclosingListRow(id, in: snapshot, memo: &rowMemo) {
        candidateRows.insert(rowId)
      }
    }
    if envChanged {
      for rowId in activeTiles.keys {
        candidateRows.insert(rowId)
      }
    }
    guard !candidateRows.isEmpty else { return (skipped, restored) }

    let scale = currentScale(view)
    // A discontinuous jump can expose several uncached rows in one publication.
    var jumpVisibleBatch: [(rowId: UInt32, nodeGen: UInt32, captured: CapturedRow)] = []
    for rowId in candidateRows {
      guard let rowNode = snapshot.node(rowId) else {
        _ = retireTile(rowId)
        continue
      }
      guard
        let captured = captureRowIfEligible(
          rowId: rowId, rowNode: rowNode, view: view, snapshot: snapshot, scale: scale)
      else {
        let oldSubtree = retireTile(rowId)
        for id in oldSubtree where snapshot.node(id) != nil { restored.append(id) }
        continue
      }
      let existing = activeTiles[rowId]
      let sameNodes =
        existing?.nodeGeneration == rowNode.generation && existing?.subtree == captured.subtree
      if sameNodes, existing?.key == captured.snapshot.key {
        skipped.formUnion(captured.subtree)
        continue
      }
      if let cached = shelf.cachedImage(for: captured.snapshot.key) {
        installCapturedTile(
          rowId: rowId, nodeGeneration: rowNode.generation, snapshotKey: captured.snapshot.key,
          image: cached, scale: scale, captured: captured, view: view, scene: snapshot,
          warmAssets: true)
        skipped.formUnion(captured.subtree)
      } else {
        // An approaching row can render synchronously if its worker is still pending.
        let scrollId = snapshot.parent(rowId)
        let scroll = scrollId >= 0 ? (view.views[UInt32(scrollId)] as? UIScrollView) : nil
        let offscreen = isFarOffscreen(rowFrame: rowNode.frame, scroll: scroll)
        if offscreen && existing == nil && scrollId >= 0 {
          let previous = pendingOffscreenRows[rowId]
          if previous?.nodeGeneration != rowNode.generation
            || previous?.captured?.snapshot.key != captured.snapshot.key
            || inFlightTokens[rowId] == nil
          {
            _ = enqueueRaster(rowId: rowId, nodeGeneration: rowNode.generation, captured: captured)
          }
          pendingOffscreenRows[rowId] = PendingRow(
            scrollId: UInt32(scrollId), node: rowNode, captured: captured)
          for descId in captured.subtree where view.views[descId] != nil {
            view.remove(descId)
          }
          skipped.formUnion(captured.subtree)
        } else if existing != nil {
          // A tile can cover a pending redraw only if it can still restore every child.
          let redraw = shelf.isScrolling && sameNodes
          if redraw
            && enqueueRaster(rowId: rowId, nodeGeneration: rowNode.generation, captured: captured)
          {
            skipped.formUnion(captured.subtree)
          } else {
            let oldSubtree = retireTile(rowId)
            for id in oldSubtree where snapshot.node(id) != nil { restored.append(id) }
            restored.append(contentsOf: captured.subtree)
            if !redraw {
              _ = enqueueRaster(
                rowId: rowId, nodeGeneration: rowNode.generation, captured: captured)
            }
          }
        } else if scroll != nil && scroll!.bounds.height > 0 {
          // Visible cold row during a jump landing or fast-scroll refill: batch for parallel P-core raster.
          jumpVisibleBatch.append((rowId, rowNode.generation, captured))
        } else if !shelf.isScrolling {
          // While resting, warm visible rows into the shelf so subsequent scroll-back is instant.
          _ = enqueueRaster(rowId: rowId, nodeGeneration: rowNode.generation, captured: captured)
        }
      }
    }
    if jumpVisibleBatch.count >= 2 {
      let count = jumpVisibleBatch.count
      for i in 0..<count { inFlightTokens.removeValue(forKey: jumpVisibleBatch[i].rowId)?.cancel() }
      let scrollParent = snapshot.parent(jumpVisibleBatch[0].rowId)
      let fast = scrollParent >= 0 && isExtremeScrollVelocity(UInt32(scrollParent))
      let results = renderBatchParallel(
        jumpVisibleBatch.map { $0.captured.snapshot }, fastVelocity: fast)
      for i in 0..<count {
        guard let img = results[i] else { continue }
        let item = jumpVisibleBatch[i]
        let tileScale: CGFloat = fast ? 1.0 : scale
        let tileKey =
          fast && scale > 1.0 ? draftKey(for: item.captured.snapshot) : item.captured.snapshot.key
        if !fast { shelf.storeRendered(key: item.captured.snapshot.key, image: img) }
        installCapturedTile(
          rowId: item.rowId, nodeGeneration: item.nodeGen, snapshotKey: tileKey, image: img,
          scale: tileScale, captured: item.captured, view: view, scene: snapshot, warmAssets: !fast)
        skipped.formUnion(item.captured.subtree)
      }
    } else if jumpVisibleBatch.count == 1 {
      let item = jumpVisibleBatch[0]
      let fast =
        snapshot.parent(item.rowId) >= 0
        && isExtremeScrollVelocity(UInt32(snapshot.parent(item.rowId)))
      if let rendered = renderOrCached(item.captured.snapshot, fast: fast) {
        inFlightTokens.removeValue(forKey: item.rowId)?.cancel()
        if !rendered.fromCache && rendered.scale == scale {
          shelf.storeRendered(key: item.captured.snapshot.key, image: rendered.image)
        }
        installCapturedTile(
          rowId: item.rowId, nodeGeneration: item.nodeGen, snapshotKey: rendered.key,
          image: rendered.image, scale: rendered.scale, captured: item.captured, view: view,
          scene: snapshot, warmAssets: rendered.scale == scale)
        skipped.formUnion(item.captured.subtree)
      } else if !shelf.isScrolling {
        _ = enqueueRaster(rowId: item.rowId, nodeGeneration: item.nodeGen, captured: item.captured)
      }
    }
    return (skipped, restored)
  }

  private func scrollOwner(_ row: UInt32, in scene: Snapshot) -> UInt32? {
    guard let parent = UInt32(exactly: scene.parent(row)), let node = scene.node(parent),
      node.flags & SceneFlag.scrolls != 0
    else { return nil }
    return parent
  }

  private func enclosingListRow(
    _ id: UInt32, in snapshot: Snapshot, memo: inout [UInt32: UInt32]
  ) -> UInt32? {
    var current = id
    var trail: [UInt32] = []
    for _ in 0..<64 {
      if let cached = memo[current] {
        for visited in trail { memo[visited] = cached }
        return cached == UInt32.max ? nil : cached
      }
      trail.append(current)
      guard let parentId = UInt32(exactly: snapshot.parent(current)),
        let parentNode = snapshot.node(parentId)
      else { break }
      if parentNode.flags & SceneFlag.scrolls != 0 {
        for visited in trail { memo[visited] = current }
        return current
      }
      current = parentId
    }
    for visited in trail { memo[visited] = UInt32.max }
    return nil
  }

  struct CapturedRow {
    let snapshot: RowRasterSnapshot
    let subtree: [UInt32]
    let hitRects: [RowRasterHitRect]
    let decodedImages: [UInt32: RowRasterDecodedAsset]
    let pendingAssets: [RowRasterPendingAsset]
  }

  func captureRowIfEligible(
    rowId: UInt32,
    rowNode: ExactSceneNode,
    view: SessionView,
    snapshot: Snapshot,
    scale: CGFloat
  ) -> CapturedRow? {
    let rowW = CGFloat(rowNode.width)
    let rowH = CGFloat(rowNode.height)
    guard rowW.isFinite, rowH.isFinite, rowW > 0, rowH > 0, scale.isFinite, scale > 0 else {
      return nil
    }
    let widthPx = Self.clampedPixelDimension(rowW * scale)
    let heightPx = Self.clampedPixelDimension(rowH * scale)
    guard widthPx > 0, heightPx > 0 else { return nil }

    let dark = view.traitCollection.userInterfaceStyle == .dark
    let priorImages = activeTiles[rowId]?.decodedImages
    let warmedImages = warmDecodedImages[rowId]
    var subtree: [UInt32] = []
    var items: [RowRasterDrawItem] = []
    var hitRects: [RowRasterHitRect] = []
    var decodedImages: [UInt32: RowRasterDecodedAsset] = [:]
    var pendingAssets: [RowRasterPendingAsset] = []
    var rootOpaque = false
    var digest: UInt64 = 14_695_981_039_346_656_037
    func mix(_ value: UInt64) {
      digest ^= value
      digest = digest &* 1_099_511_628_211
    }

    enum WalkEntry {
      case node(UInt32, CGPoint, CGFloat)
      case popClip
    }
    var stack: [WalkEntry] = [.node(rowId, .zero, 0)]
    while let entry = stack.popLast() {
      guard case .node(let id, let origin, let parentRadius) = entry else {
        items.append(.popClip)
        continue
      }
      guard let n = snapshot.node(id) else { return nil }
      let isBox = n.kind == SceneKind.box.rawValue
      let isText = n.kind == SceneKind.text.rawValue
      let isButton =
        n.kind == SceneKind.button.rawValue || n.kind == SceneKind.pressable.rawValue
      let rect = CGRect(
        x: origin.x + (id == rowId ? 0 : CGFloat(n.x)),
        y: origin.y + (id == rowId ? 0 : CGFloat(n.y)),
        width: CGFloat(n.width),
        height: CGFloat(n.height)
      )
      let asset =
        isBox || isText || isButton
        ? nil : rowRasterPendingAsset(view, snapshot, id, n.generation, rect, scale)
      let isImageNode = asset != nil
      guard isBox || isText || isButton || isImageNode else { return nil }
      let effectiveDisqualified =
        isButton ? (Self.disqualifiedFlags & ~SceneFlag.focusable) : Self.disqualifiedFlags
      guard n.flags & effectiveDisqualified == 0 else { return nil }
      // Single O(1) FFI table-mask check (LLP 1250.002 D3).
      let mask = exact_snapshot_node_table_mask(snapshot.raw, id)
      let permitted =
        Self.allowedTableMask | (isImageNode ? Self.imageTableMask : 0)
        | ((isBox || isText || isImageNode) ? (Self.clipRectBit | Self.paintOrderBit) : 0)
        | (isButton ? (Self.slopBit | Self.paintOrderBit) : 0)
      guard (mask & ~permitted) == 0 else { return nil }
      if (mask & Self.paintOrderBit) != 0 {
        guard let po: ExactScenePaintOrder = snapshot.row(id, .paintorder),
          po.rank >= 0, po.rank <= 1, po.isolated == 0
        else { return nil }
      }

      subtree.append(id)
      mix(UInt64(n.kind))
      mix(UInt64(rect.origin.x.bitPattern))
      mix(UInt64(rect.origin.y.bitPattern))
      mix(UInt64(rect.size.width.bitPattern))
      mix(UInt64(rect.size.height.bitPattern))

      if (isButton || (n.flags & SceneFlag.pressable != 0)) && n.flags & SceneFlag.disabled == 0 {
        hitRects.append(RowRasterHitRect(rect: rect, node: id, generation: n.generation))
        mix(UInt64(id) << 32 | UInt64(n.generation))
      }

      var ownClipRadius: CGFloat = 0
      if (mask & Self.paintBit) != 0, let p: ExactScenePaint = snapshot.row(id, .paint) {
        let uniformRadii =
          p.top_left_x == p.top_left_y && p.top_left_x == p.top_right_x
          && p.top_left_x == p.bottom_right_x && p.top_left_x == p.bottom_left_x
          && p.top_right_x == p.top_right_y && p.bottom_right_x == p.bottom_right_y
          && p.bottom_left_x == p.bottom_left_y
        guard uniformRadii else { return nil }
        let bgRaw = dark ? p.background_dark : p.background_light
        let fill = bgRaw == 0 ? nil : unpackRGBA(bgRaw)
        let topRaw = dark ? p.top_dark : p.top_light
        let rightRaw = dark ? p.right_dark : p.right_light
        let bottomRaw = dark ? p.bottom_dark : p.bottom_light
        let leftRaw = dark ? p.left_dark : p.left_light
        let topSide = RowRasterBorderSide(
          width: CGFloat(max(0, p.top)), color: p.top > 0 && topRaw != 0 ? unpackRGBA(topRaw) : nil)
        let rightSide = RowRasterBorderSide(
          width: CGFloat(max(0, p.right)),
          color: p.right > 0 && rightRaw != 0 ? unpackRGBA(rightRaw) : nil)
        let bottomSide = RowRasterBorderSide(
          width: CGFloat(max(0, p.bottom)),
          color: p.bottom > 0 && bottomRaw != 0 ? unpackRGBA(bottomRaw) : nil)
        let leftSide = RowRasterBorderSide(
          width: CGFloat(max(0, p.left)),
          color: p.left > 0 && leftRaw != 0 ? unpackRGBA(leftRaw) : nil)
        let radius = CGFloat(max(0, p.top_left_x))
        if radius > 0
          && (isImageNode || (mask & Self.clipRectBit) != 0
            || (isBox && !snapshot.children(id).isEmpty))
        {
          ownClipRadius = radius
        }
        if id == rowId, let fill, fill.a >= 1.0, radius == 0, (mask & Self.clipRectBit) == 0 {
          rootOpaque = true
        }
        mix(UInt64(bgRaw))
        mix(UInt64(topRaw) ^ (UInt64(bottomRaw) << 16))
        mix(UInt64(leftRaw) ^ (UInt64(rightRaw) << 16))
        mix(UInt64(p.top.bitPattern) ^ (UInt64(p.bottom.bitPattern) << 32))
        mix(UInt64(p.left.bitPattern) ^ (UInt64(p.right.bitPattern) << 32))
        mix(UInt64(p.top_left_x.bitPattern))
        if fill != nil || topSide.color != nil || rightSide.color != nil || bottomSide.color != nil
          || leftSide.color != nil
        {
          items.append(
            .styledBox(
              rect: rect,
              fill: fill,
              top: topSide,
              right: rightSide,
              bottom: bottomSide,
              left: leftSide,
              cornerRadius: radius
            )
          )
        }
      }

      var pushedClip = false
      if (mask & Self.clipRectBit) != 0, let c: ExactSceneClipRect = snapshot.row(id, .cliprect) {
        let clipRect = CGRect(
          x: rect.minX + CGFloat(c.x), y: rect.minY + CGFloat(c.y),
          width: CGFloat(c.width), height: CGFloat(c.height))
        items.append(.pushClip(rect: clipRect, cornerRadius: ownClipRadius))
        mix(0x434C_4950)
        mix(UInt64(clipRect.origin.x.bitPattern) ^ (UInt64(clipRect.origin.y.bitPattern) << 1))
        mix(UInt64(clipRect.size.width.bitPattern) ^ (UInt64(clipRect.size.height.bitPattern) << 1))
        mix(UInt64(ownClipRadius.bitPattern))
        pushedClip = true
      }

      if let asset {
        let cached = rowRasterCachedAsset(view, asset)
        if let natural = cached?.1, reportedNaturalSizes[id] != asset {
          reportedNaturalSizes[id] = asset
          rowRasterReportNaturalSize(view, asset, natural)
        }
        if let image = cached?.0 ?? asset.retained(warmedImages?[id], priorImages?[id]) {
          let radius = max(ownClipRadius, parentRadius)
          decodedImages[id] = RowRasterDecodedAsset(request: asset, image: image)
          mix(UInt64(bitPattern: Int64(ObjectIdentifier(image).hashValue)))
          mix(UInt64(image.width) << 32 | UInt64(image.height))
          mix(UInt64(asset.mode.rawValue))
          mix(UInt64(radius.bitPattern))
          items.append(
            .image(rect: rect, cgImage: image, cornerRadius: radius, contentMode: asset.mode))
        } else {
          pendingAssets.append(asset)
          mix(0x5045_4E44_494E_4721)
          // A reused placeholder must still schedule the new node's decode.
          mix(UInt64(asset.nodeId) << 32 | UInt64(asset.nodeGeneration))
          mix(UInt64(asset.scale.bitPattern))
          mix(UInt64(bitPattern: Int64(asset.style)))
          mix(UInt64(asset.kind) | (UInt64(asset.fit) << 8))
          for b in asset.name.utf8 { mix(UInt64(b)) }
        }
      }

      if isText {
        let text = snapshot.text(id)
        let headingSpec = rowRasterHeadingSpec(snapshot, id)
        let fontSize = CGFloat(headingSpec?.size ?? snapshot.font(id) ?? view.font)
        let inkRow: ExactSceneTextColour? =
          (mask & Self.textColourBit) != 0 ? snapshot.row(id, .textcolour) : nil
        let inkRaw = inkRow.map { dark ? $0.dark : $0.light } ?? (dark ? 0xFFFF_FFFF : 0x0000_00FF)
        let color = unpackRGBA(inkRaw)
        let textStyle: RowRasterTextStyle
        if (mask & Self.textStyleBit) != 0 {
          guard let parsed = rowRasterTextStyle(snapshot, id) else { return nil }
          if parsed.weight == 0, let h = headingSpec {
            textStyle = RowRasterTextStyle(
              weight: h.weight,
              italic: parsed.italic,
              alignment: parsed.alignment,
              clamp: parsed.clamp,
              ellipsis: parsed.ellipsis,
              tabularNums: parsed.tabularNums,
              lineHeight: parsed.lineHeight,
              rtl: parsed.rtl,
              monospace: parsed.monospace,
              whiteSpace: parsed.whiteSpace
            )
          } else {
            textStyle = parsed
          }
        } else if let h = headingSpec {
          textStyle = RowRasterTextStyle(weight: h.weight)
        } else {
          textStyle = RowRasterTextStyle()
        }
        // Fail closed to native UIKit when preserved-whitespace text contains tabs (`\t`),
        // since `Typography.swift` configures 8-space tab stops while CoreText defaults to 28 pt.
        if (textStyle.whiteSpace == 1 || textStyle.whiteSpace == 4) && text.contains("\t") {
          return nil
        }
        mix(UInt64(inkRaw))
        mix(UInt64(fontSize.bitPattern))
        mix(
          UInt64(textStyle.weight) | (UInt64(textStyle.alignment) << 12)
            | (UInt64(textStyle.clamp) << 16) | (textStyle.italic ? 1 << 32 : 0)
            | (textStyle.ellipsis ? 1 << 33 : 0) | (textStyle.tabularNums ? 1 << 34 : 0)
            | (textStyle.rtl ? 1 << 35 : 0) | (textStyle.monospace ? 1 << 36 : 0)
            | (UInt64(textStyle.whiteSpace) << 37))
        if let lh = textStyle.lineHeight { mix(UInt64(lh.bitPattern)) }
        for b in text.utf8 { mix(UInt64(b)) }
        items.append(
          .styledText(rect: rect, text: text, fontSize: fontSize, style: textStyle, color: color))
      }

      let kids = snapshot.children(id)
      let orderedKids: [UInt32]
      if kids.count > 1,
        kids.contains(where: {
          (exact_snapshot_node_table_mask(snapshot.raw, $0) & Self.paintOrderBit) != 0
        })
      {
        orderedKids = kids.enumerated().sorted { a, b in
          let ra = (snapshot.row(a.element, .paintorder) as ExactScenePaintOrder?)?.rank ?? 0
          let rb = (snapshot.row(b.element, .paintorder) as ExactScenePaintOrder?)?.rank ?? 0
          return ra == rb ? a.offset < b.offset : ra < rb
        }.map(\.element)
      } else {
        orderedKids = kids
      }
      if pushedClip { stack.append(.popClip) }
      for child in orderedKids.reversed() {
        stack.append(.node(child, rect.origin, ownClipRadius))
      }
    }

    guard !items.isEmpty else { return nil }
    let key = RowRasterKey(
      contentDigest: digest,
      envEpoch: shelf.envEpoch,
      widthPx: widthPx,
      heightPx: heightPx
    )
    let rasterSnap = RowRasterSnapshot(
      key: key,
      sizePt: CGSize(width: rowW, height: rowH),
      scale: scale,
      isOpaque: rootOpaque,
      items: items
    )
    return CapturedRow(
      snapshot: rasterSnap,
      subtree: subtree,
      hitRects: hitRects,
      decodedImages: decodedImages,
      pendingAssets: pendingAssets
    )
  }

  private func unpackRGBA(_ packed: UInt32) -> RowRasterRGBA {
    RowRasterRGBA(
      r: CGFloat((packed >> 24) & 0xFF) / 255.0,
      g: CGFloat((packed >> 16) & 0xFF) / 255.0,
      b: CGFloat((packed >> 8) & 0xFF) / 255.0,
      a: CGFloat(packed & 0xFF) / 255.0
    )
  }

  func installTile(
    rowId: UInt32,
    nodeGeneration: UInt32,
    snapshotKey: RowRasterKey,
    isOpaque: Bool,
    image: CGImage,
    scale: CGFloat,
    subtree: [UInt32],
    hitRects: [RowRasterHitRect],
    decodedImages: [UInt32: RowRasterDecodedAsset],
    view: SessionView,
    scene: Snapshot
  ) {
    if pendingOffscreenRows.removeValue(forKey: rowId) != nil {
      inFlightTokens.removeValue(forKey: rowId)?.cancel()
    }
    let placed = view.placement(rowId)
    let parent = placed?.0 ?? view
    let frame = placed?.1 ?? scene.node(rowId)?.frame ?? .zero
    let scrollParentId = parent is UIScrollView ? UInt32(clamping: parent.tag) : UInt32.max
    let hostView: RasterRowHostView
    let wasActive = activeTiles[rowId] != nil
    if let old = activeTiles.removeValue(forKey: rowId) {
      shelf.unpin(old.key)
      hostView = old.view
    } else if scrollParentId != UInt32.max,
      var bucket = scrollerViewPool[scrollParentId],
      let reused = bucket.popLast()
    {
      scrollerViewPool[scrollParentId] = bucket
      reused.isHidden = false
      hostView = reused
    } else {
      let v = viewPool.popLast() ?? RasterRowHostView(frame: .zero)
      v.isHidden = false
      hostView = v
    }
    for descId in subtree {
      if view.views[descId] != nil {
        view.remove(descId)
      }
    }
    hostView.install(
      image: image,
      scale: scale,
      frame: frame,
      isOpaque: isOpaque,
      hitRects: hitRects,
      onTap: hitRects.isEmpty
        ? nil
        : { [weak view] hit in
          guard let view, let current = view.snapshot,
            let node = current.node(hit.node),
            node.generation == hit.generation,
            !current.inert(node.node),
            node.flags & SceneFlag.disabled == 0
          else { return }
          view.dispatchPress(node.node, generation: node.generation, snapshot: current)
        }
    )
    let reparented = hostView.superview !== parent
    if reparented { parent.addSubview(hostView) }
    #if APPEARANCE
      hostView.layer.zPosition = view.mountedRank(rowId, scene)
    #endif
    shelf.pin(snapshotKey)
    // An uncached decode must survive the worker's final snapshot check.
    if var warmed = warmDecodedImages[rowId] {
      for (id, decoded) in decodedImages where warmed[id]?.request == decoded.request {
        warmed[id] = nil
      }
      warmDecodedImages[rowId] = warmed.isEmpty ? nil : warmed
    }
    activeTiles[rowId] = ActiveTile(
      key: snapshotKey,
      nodeGeneration: nodeGeneration,
      isOpaque: isOpaque,
      view: hostView,
      subtree: subtree,
      decodedImages: decodedImages
    )
    if (!wasActive || reparented) && scrollParentId != UInt32.max {
      if batchingTiles {
        orderChanged = true
      } else {
        orderTiles(scrollParentId, parent, view: view, scene: scene)
      }
    }
  }

  private func children(_ id: UInt32, view: SessionView, scene: Snapshot) -> [UInt32] {
    #if APPEARANCE
      return view.paintChildren(id, in: scene)
    #else
      return scene.children(id)
    #endif
  }

  // A row can share the scroll view with native descendants of a viewless sibling.
  private func orderTiles(_ id: UInt32, _ scroll: UIView, view: SessionView, scene: Snapshot) {
    var stack = Array(children(id, view: view, scene: scene).reversed())
    var ordered: [UIView] = []
    while let child = stack.popLast() {
      if let sibling = activeTiles[child]?.view ?? view.views[child] {
        if sibling.superview === scroll { ordered.append(sibling) }
      } else if pendingOffscreenRows[child] == nil {
        stack.append(contentsOf: children(child, view: view, scene: scene).reversed())
      }
    }
    guard ordered.count > 1 else { return }
    let ranks = Dictionary(
      uniqueKeysWithValues: scroll.subviews.enumerated().map { (ObjectIdentifier($1), $0) })
    guard
      zip(ordered, ordered.dropFirst()).contains(where: {
        ranks[ObjectIdentifier($0), default: 0] > ranks[ObjectIdentifier($1), default: 0]
      })
    else { return }
    var anchor: UIView?
    for sibling in ordered {
      if sibling is RasterRowHostView {
        if let anchor {
          scroll.insertSubview(sibling, aboveSubview: anchor)
        } else {
          scroll.insertSubview(sibling, at: 0)
        }
      }
      anchor = sibling
    }
  }

  // A scroll or trait callback can need native views without another scene revision.
  private func restoreNativeRow(_ rowId: UInt32, view: SessionView, scene: Snapshot) {
    let ids = retireTile(rowId).filter { scene.node($0) != nil }
    for id in ids {
      view.update(id)
      guard let object = view.views[id], let node = scene.node(id) else { continue }
      let inert = scene.inert(id)
      view.applyInputGate(object, node, enabled: !inert && node.flags & SceneFlag.disabled == 0)
      #if ACCESSIBILITY_HIDDEN
        object.accessibilityElementsHidden =
          inert || view.accessPathHidden(id, in: scene, covered: nil)
      #else
        if inert { object.accessibilityElementsHidden = true }
      #endif
    }
    var lastView: [ObjectIdentifier: UIView] = [:]
    var lastLayer: [ObjectIdentifier: CALayer] = [:]
    // A flat row shares its scroll view with the previous row's last mounted child.
    if let parent = UInt32(exactly: scene.parent(rowId)), let scroll = view.views[parent] {
      let key = ObjectIdentifier(scroll)
      var earlier = Array(children(parent, view: view, scene: scene).prefix { $0 != rowId })
      while let id = earlier.popLast() {
        if let sibling = view.views[id] ?? activeTiles[id]?.view {
          guard sibling.superview === scroll else { continue }
          lastView[key] = sibling
          break
        }
        #if APPEARANCE
          if lastLayer[key] == nil, let layer = view.layers[id], layer.superlayer === scroll.layer {
            lastLayer[key] = layer
          }
        #endif
        earlier.append(contentsOf: children(id, view: view, scene: scene))
      }
    }
    for id in ids {
      view.mount(
        id, ordering: true, tail: false, framing: true, lastView: &lastView, lastLayer: &lastLayer)
    }
  }

  /// Keep recycled views hidden in the scroll view to avoid rebuilding its layer hierarchy.
  @discardableResult
  private func retireTile(_ rowId: UInt32) -> [UInt32] {
    deferredAssetRepaints.removeValue(forKey: rowId)
    warmDecodedImages.removeValue(forKey: rowId)
    if let owner { cancelWarmAssets(rowId, view: owner) }
    inFlightTokens.removeValue(forKey: rowId)?.cancel()
    if let pending = pendingOffscreenRows.removeValue(forKey: rowId) { return pending.subtree }
    guard let tile = activeTiles.removeValue(forKey: rowId) else { return [] }
    shelf.unpin(tile.key)
    tile.view.clearForReuse()
    if let scroll = tile.view.superview as? UIScrollView {
      let sid = UInt32(clamping: scroll.tag)
      var bucket = scrollerViewPool[sid] ?? []
      if bucket.count < 48 {
        tile.view.isHidden = true
        bucket.append(tile.view)
        scrollerViewPool[sid] = bucket
        return tile.subtree
      }
    }
    tile.view.removeFromSuperview()
    if viewPool.count < 64 { viewPool.append(tile.view) }
    return tile.subtree
  }

  private func repositionActiveTiles(view: SessionView, snapshot: Snapshot) {
    var exposed: [UInt32: UIScrollView] = [:]
    var reordered: [UInt32: UIView] = [:]
    for (rowId, tile) in activeTiles {
      guard let (parent, frame) = view.placement(rowId) else {
        retireTile(rowId)
        continue
      }
      let moved = tile.view.superview !== parent
      if moved { parent.addSubview(tile.view) }
      #if APPEARANCE
        let z = view.mountedRank(rowId, snapshot)
        if tile.view.layer.zPosition != z {
          tile.view.layer.zPosition = z
          reordered[UInt32(clamping: parent.tag)] = parent
        }
      #endif
      if (moved || orderChanged) && parent is UIScrollView {
        reordered[UInt32(clamping: parent.tag)] = parent
      }
      if tile.view.frame != frame {
        tile.view.frame = frame
      }
      if let repaint = deferredAssetRepaints[rowId], let scroll = parent as? UIScrollView,
        scroll.bounds.intersects(frame)
      {
        exposed[repaint.scrollId] = scroll
      }
    }
    orderChanged = false
    for (id, scroll) in reordered {
      orderTiles(id, scroll, view: view, scene: snapshot)
    }
    for scroll in exposed.values {
      flushDeferredAssetRepaints(view: view, scroll: scroll)
    }
  }

  @discardableResult
  func enqueueRaster(rowId: UInt32, nodeGeneration: UInt32, captured: CapturedRow) -> Bool {
    guard let scene = owner?.snapshot, let scrollParent = scrollOwner(rowId, in: scene)
    else { return false }
    // Draft workers can only hand their result to an offscreen row. A live tile
    // keeps its previous image until the replacement passes the full key check.
    let fastOffscreen =
      activeTiles[rowId] == nil && captured.snapshot.scale > 1
      && isExtremeScrollVelocity(scrollParent)
    let renderScale = fastOffscreen ? 1 : captured.snapshot.scale
    let renderSnap: RowRasterSnapshot
    if fastOffscreen {
      let lowKey = draftKey(for: captured.snapshot)
      renderSnap = RowRasterSnapshot(
        key: lowKey,
        sizePt: captured.snapshot.sizePt,
        scale: renderScale,
        isOpaque: captured.snapshot.isOpaque,
        items: captured.snapshot.items
      )
    } else {
      renderSnap = captured.snapshot
    }
    var admission = shelf.reserve(
      node: rowId,
      nodeGeneration: nodeGeneration,
      key: renderSnap.key
    )
    if case .refusedBudgetDuringScroll = admission {
      shelf.trimUnpinnedForRefill(neededBytes: renderSnap.key.alignedByteCount ?? 0)
      admission = shelf.reserve(
        node: rowId,
        nodeGeneration: nodeGeneration,
        key: renderSnap.key
      )
    }
    let expectedKey = captured.snapshot.key
    let expectedEpoch = shelf.envEpoch
    if case .refusedPinnedBudget = admission {
      // The uncached image can replace its live tile or fill the original deferred row.
      inFlightTokens[rowId]?.cancel()
      let token = RasterCancelToken()
      inFlightTokens[rowId] = token
      let cache = renderCache
      queue.async { [weak self] in
        let image = token.isCancelled ? nil : RowRasterPainter.render(renderSnap, cache: cache)
        DispatchQueue.main.async {
          guard let self, let owner = self.owner, let scene = owner.snapshot else { return }
          guard !token.isCancelled, self.inFlightTokens[rowId] === token,
            self.shelf.envEpoch == expectedEpoch
          else { return }
          self.inFlightTokens.removeValue(forKey: rowId)
          guard let image, let node = scene.node(rowId), node.generation == nodeGeneration,
            self.scrollOwner(rowId, in: scene) == scrollParent
          else { return }
          let current: CapturedRow
          if let pending = self.pendingOffscreenRows[rowId] {
            guard pending.nodeGeneration == nodeGeneration,
              pending.captured?.snapshot.key == expectedKey
            else { return }
            current = captured
          } else {
            guard self.activeTiles[rowId]?.nodeGeneration == nodeGeneration,
              let fresh = self.captureRowIfEligible(
                rowId: rowId, rowNode: node, view: owner, snapshot: scene,
                scale: self.currentScale(owner)),
              fresh.snapshot.key == expectedKey
            else { return }
            current = fresh
          }
          self.installCapturedTile(
            rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: renderSnap.key,
            image: image, scale: renderScale, captured: current, view: owner, scene: scene,
            warmAssets: !fastOffscreen)
        }
      }
      return true
    }
    guard case .admitted(let stamp) = admission else { return false }
    inFlightTokens[rowId]?.cancel()
    let token = RasterCancelToken()
    inFlightTokens[rowId] = token
    let cache = renderCache
    queue.async { [weak self] in
      // Fast pre-render cancellation: skip CoreGraphics allocation & glyph rasterization entirely
      // when the row already scrolled out or was materialized synchronously (`LLP 1250.002`).
      let image = token.isCancelled ? nil : RowRasterPainter.render(renderSnap, cache: cache)
      DispatchQueue.main.async {
        guard let self, let owner = self.owner, let scene = owner.snapshot else { return }
        let isLatest = !token.isCancelled && self.inFlightTokens[rowId] === token
        if self.inFlightTokens[rowId] === token {
          self.inFlightTokens.removeValue(forKey: rowId)
        }
        let currentGen = scene.node(rowId)?.generation
        let admitted = self.shelf.finishWorker(
          stamp: stamp,
          image: (fastOffscreen || !isLatest) ? nil : image,
          currentNodeGeneration: currentGen
        )
        guard isLatest, self.shelf.envEpoch == expectedEpoch,
          self.scrollOwner(rowId, in: scene) == scrollParent
        else { return }
        let matchesPending =
          self.pendingOffscreenRows[rowId].map {
            $0.nodeGeneration == nodeGeneration && $0.captured?.snapshot.key == expectedKey
          } ?? false
        if fastOffscreen, let image, currentGen == nodeGeneration, matchesPending {
          self.installCapturedTile(
            rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: stamp.key, image: image,
            scale: 1.0, captured: captured, view: owner, scene: scene, warmAssets: false)
          return
        }
        guard admitted, let image, currentGen == nodeGeneration else {
          // Do NOT fall back to synchronous main-thread rendering if the row was already
          // evicted/cancelled by scrolling; only re-enqueue if still visible in the viewport.
          return
        }
        // Only install directly when the row was still waiting offscreen or matches its captured key;
        // skipping redundant full-tree re-capture when `matchesPending` cuts main CPU dramatically!
        if matchesPending {
          self.installCapturedTile(
            rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: stamp.key, image: image,
            scale: captured.snapshot.scale, captured: captured, view: owner, scene: scene,
            warmAssets: true)
          self.retryDeferredMatchingKey(stamp.key, view: owner, scene: scene)
          return
        }
        // Re-verify row still matches digest before host-local presentation swap (no nested CATransaction.commit).
        guard let rowNode = scene.node(rowId),
          let fresh = self.captureRowIfEligible(
            rowId: rowId, rowNode: rowNode, view: owner, snapshot: scene,
            scale: captured.snapshot.scale),
          fresh.snapshot.key == stamp.key
        else { return }
        self.installCapturedTile(
          rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: stamp.key, image: image,
          scale: captured.snapshot.scale, captured: fresh, view: owner, scene: scene,
          warmAssets: true)
        self.retryDeferredMatchingKey(stamp.key, view: owner, scene: scene)
      }
    }
    return true
  }
}

// Generic fallbacks when the product does not link `IMAGES` or `TEXT_STYLES` (`P9`). Concrete
// overloads in `Links.swift` outrank these when those capabilities are enabled.
@inline(__always)
private func coordinateImageDecodedBudget<T: UIView>(_: T, limitBytes: Int) {}

@inline(__always)
private func trimImageDecodedCache<T: UIView>(_: T, to targetBytes: Int) {}

@inline(__always)
private func rowRasterTextStyle<T>(_: T, _: UInt32) -> RowRasterTextStyle? { RowRasterTextStyle() }

@inline(__always)
private func rowRasterHeadingTableMask<T>(_: T.Type) -> UInt64 { 0 }

@inline(__always)
private func rowRasterHeadingSpec<T>(_: T, _: UInt32) -> (size: Float, weight: UInt32)? { nil }

@inline(__always)
private func rowRasterCachedAsset<T: UIView>(
  _: T, _: RowRasterPendingAsset
) -> (CGImage, CGSize)? { nil }

@inline(__always)
private func rowRasterReportNaturalSize<T: UIView>(
  _: T, _: RowRasterPendingAsset, _: CGSize
) {}

@inline(__always)
private func rowRasterPendingAsset<T: UIView>(
  _: T, _: Snapshot, _: UInt32, _: UInt32, _: CGRect, _: CGFloat
) -> RowRasterPendingAsset? { nil }

@inline(__always)
private func rowRasterImageTableMask() -> UInt64 {
  #if IMAGES
    (1 << SceneTable.imagesource.rawValue) | (1 << SceneTable.imagestyle.rawValue)
  #else
    0
  #endif
}
