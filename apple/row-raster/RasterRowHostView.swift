import CoreGraphics
import QuartzCore
import UIKit

/// Row-local hit target for a pressable node inside a rasterized row (`LLP 1238.000` Slice 2).
struct RowRasterHitRect {
  let rect: CGRect
  let node: UInt32
  let generation: UInt32
}

private let rasterDisabledActions: [String: CAAction] = [
  "position": NSNull(), "bounds": NSNull(), "frame": NSNull(), "contents": NSNull(),
  "contentsScale": NSNull(), "opaque": NSNull(), "onOrderIn": NSNull(), "onOrderOut": NSNull(),
]

/// Host view mounting a pre-rasterized list row `CGImage` (`LLP 1238.000` D3, `LLP 1250.002`).
final class RasterRowHostView: UIView {
  private var hitRects: [RowRasterHitRect] = []
  private var onTap: ((RowRasterHitRect) -> Void)?
  private var tapRecognizer: UITapGestureRecognizer?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = false
    isOpaque = false
    isAccessibilityElement = false
    accessibilityElementsHidden = true
    insetsLayoutMarginsFromSafeArea = false
    layer.contentsGravity = .resize
    layer.actions = rasterDisabledActions
  }

  override var canBecomeFocused: Bool { false }
  override var preferredFocusEnvironments: [any UIFocusEnvironment] { [] }

  required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

  func install(
    image: CGImage,
    scale: CGFloat,
    frame: CGRect,
    isOpaque: Bool = false,
    hitRects: [RowRasterHitRect] = [],
    onTap: ((RowRasterHitRect) -> Void)? = nil
  ) {
    if self.frame != frame { self.frame = frame }
    self.hitRects = hitRects
    self.onTap = onTap
    if self.isOpaque != isOpaque {
      self.isOpaque = isOpaque
      layer.isOpaque = isOpaque
    }
    if layer.contentsScale != scale { layer.contentsScale = scale }
    layer.contents = image
    let interactive = !hitRects.isEmpty
    if isUserInteractionEnabled != interactive { isUserInteractionEnabled = interactive }
    if interactive && tapRecognizer == nil {
      let tap = UITapGestureRecognizer(target: self, action: #selector(handleConfirmedTap(_:)))
      tap.cancelsTouchesInView = false
      tap.delaysTouchesBegan = false
      addGestureRecognizer(tap)
      tapRecognizer = tap
    }
    tapRecognizer?.isEnabled = interactive
  }

  func clearForReuse() {
    layer.contents = nil
    layer.zPosition = 0
    hitRects.removeAll(keepingCapacity: true)
    onTap = nil
    isUserInteractionEnabled = false
    tapRecognizer?.isEnabled = false
  }

  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    guard !hitRects.isEmpty else { return false }
    return hitRects.contains { $0.rect.contains(point) }
  }

  @objc private func handleConfirmedTap(_ recognizer: UITapGestureRecognizer) {
    guard recognizer.state == .ended, let onTap else { return }
    let loc = recognizer.location(in: self)
    if let hit = hitRects.last(where: { $0.rect.contains(loc) }) {
      onTap(hit)
    }
  }
}

extension RowRasterHost {
  final class WarmTicket {
    let generation: UInt32
    let request: RowRasterPendingAsset
    var handle: (NSString, UUID)?

    init(_ generation: UInt32, _ request: RowRasterPendingAsset) {
      self.generation = generation
      self.request = request
    }

    func cancel(_ view: SessionView) {
      if let (key, ticket) = handle { rowRasterCancelAsset(view, key, ticket) }
    }
  }

  func cancelWarmAssets(_ rowId: UInt32, view: SessionView) {
    guard let tickets = warmingAssets.removeValue(forKey: rowId) else { return }
    for held in tickets.values { held.cancel(view) }
  }

  func rebalanceWarmAssetPriorities(view: SessionView, scroll: UIScrollView) {
    guard let scene = view.snapshot, scroll.bounds.height > 0 else { return }
    let scrollId = UInt32(clamping: scroll.tag)
    let port = scroll.bounds.height
    let visMin = scroll.contentOffset.y - 40
    let visMax = scroll.contentOffset.y + port + 40
    for (rowId, tickets) in warmingAssets {
      guard scene.parent(rowId) == Int64(scrollId), let rowNode = scene.node(rowId) else {
        continue
      }
      let onScreen = rowNode.frame.maxY >= visMin && rowNode.frame.minY <= visMax
      for held in tickets.values {
        if let (key, ticket) = held.handle {
          rowRasterUpdateAssetPriority(view, key, ticket, onScreen: onScreen)
        }
      }
    }
  }

  func flushDeferredAssetRepaints(view: SessionView, scroll: UIScrollView) {
    guard let scene = view.snapshot, scroll.bounds.height > 0 else { return }
    let scrollId = UInt32(clamping: scroll.tag)
    let port = scroll.bounds.height
    let visMin = scroll.contentOffset.y - port * 0.5
    let visMax = scroll.contentOffset.y + port * 1.5
    let vel = currentScrollVelocity(scrollId)
    var ready: [(rowId: UInt32, nodeGeneration: UInt32)] = []
    for (rowId, entry) in deferredAssetRepaints where entry.scrollId == scrollId {
      guard let rowNode = scene.node(rowId),
        rowNode.generation == entry.nodeGeneration,
        activeTiles[rowId]?.nodeGeneration == entry.nodeGeneration
      else {
        deferredAssetRepaints.removeValue(forKey: rowId)
        continue
      }
      if vel >= 10_000 { continue }
      if rowNode.frame.maxY >= visMin && rowNode.frame.minY <= visMax {
        ready.append((rowId, entry.nodeGeneration))
      }
    }
    guard !ready.isEmpty else { return }
    let scale = currentScale(view)
    for item in ready {
      if repaintTileAfterWarm(
        rowId: item.rowId, nodeGeneration: item.nodeGeneration, view: view, scene: scene,
        scale: scale)
      {
        deferredAssetRepaints.removeValue(forKey: item.rowId)
      }
    }
  }

  @discardableResult
  func repaintTileAfterWarm(
    rowId: UInt32,
    nodeGeneration: UInt32,
    view: SessionView,
    scene: Snapshot,
    scale: CGFloat
  ) -> Bool {
    guard let rowNode = scene.node(rowId),
      rowNode.generation == nodeGeneration,
      activeTiles[rowId]?.nodeGeneration == nodeGeneration,
      let fresh = captureRowIfEligible(
        rowId: rowId, rowNode: rowNode, view: view, snapshot: scene, scale: scale)
    else { return true }
    if fresh.snapshot.key != activeTiles[rowId]?.key {
      guard let cached = shelf.cachedImage(for: fresh.snapshot.key) else {
        return enqueueRaster(rowId: rowId, nodeGeneration: nodeGeneration, captured: fresh)
      }
      installTile(
        rowId: rowId, nodeGeneration: nodeGeneration, snapshotKey: fresh.snapshot.key,
        isOpaque: fresh.snapshot.isOpaque, image: cached, scale: scale,
        subtree: fresh.subtree, hitRects: fresh.hitRects, decodedImages: fresh.decodedImages,
        view: view, scene: scene)
    }
    return scheduleAssetWarm(
      rowId: rowId, nodeGeneration: nodeGeneration, pendingAssets: fresh.pendingAssets, view: view)
  }

  @discardableResult
  func scheduleAssetWarm(
    rowId: UInt32,
    nodeGeneration: UInt32,
    pendingAssets: [RowRasterPendingAsset],
    view: SessionView
  ) -> Bool {
    guard !pendingAssets.isEmpty else {
      cancelWarmAssets(rowId, view: view)
      return true
    }
    let onScreen: Bool
    let skipRemoteLookahead: Bool
    let scrollVel: CGFloat
    if let scene = view.snapshot, let rowNode = scene.node(rowId) {
      let scrollId = scene.parent(rowId)
      if scrollId >= 0, let scroll = view.views[UInt32(scrollId)] as? UIScrollView,
        scroll.bounds.height > 0
      {
        onScreen = !isFarOffscreen(rowFrame: rowNode.frame, scroll: scroll)
        scrollVel = currentScrollVelocity(UInt32(scrollId))
        skipRemoteLookahead = (!onScreen && scrollVel >= 1_500) || scrollVel >= 10_000
      } else {
        onScreen = true
        scrollVel = 0
        skipRemoteLookahead = false
      }
    } else {
      onScreen = true
      scrollVel = 0
      skipRemoteLookahead = false
    }
    // Sort larger images (e.g. hero photos) before small thumbnails so visible hero regions
    // claim HTTP socket slots first under high-latency / choppy networks.
    let orderedAssets =
      pendingAssets.count > 1
      ? pendingAssets.sorted {
        ($0.pixels.width * $0.pixels.height) > ($1.pixels.width * $1.pixels.height)
      }
      : pendingAssets
    var deferredRemote = false
    // A row can have a local decode in flight while a remote image waits for visibility.
    var previous = warmingAssets.removeValue(forKey: rowId) ?? [:]
    var tickets: [UInt32: WarmTicket] = [:]
    var starts: [WarmTicket] = []
    for asset in orderedAssets {
      if let held = previous[asset.nodeId], held.generation == nodeGeneration,
        held.request == asset
      {
        tickets[asset.nodeId] = previous.removeValue(forKey: asset.nodeId)
        continue
      }
      if skipRemoteLookahead && asset.kind == 0 {
        deferredRemote = true
        continue
      }
      let ticket = WarmTicket(nodeGeneration, asset)
      tickets[asset.nodeId] = ticket
      starts.append(ticket)
    }
    // A bundled cache hit can repaint immediately. Publish the whole batch first.
    if !tickets.isEmpty { warmingAssets[rowId] = tickets }
    for held in previous.values { held.cancel(view) }
    for ticket in starts {
      let asset = ticket.request
      guard warmingAssets[rowId]?[asset.nodeId] === ticket else { continue }
      ticket.handle = rowRasterWarmAsset(view, asset, onScreen: onScreen) {
        [weak self, weak view, weak ticket] cgImage in
        guard let self, let ticket, self.warmingAssets[rowId]?[asset.nodeId] === ticket else {
          return
        }
        self.warmingAssets[rowId]?.removeValue(forKey: asset.nodeId)
        if self.warmingAssets[rowId]?.isEmpty == true { self.warmingAssets[rowId] = nil }
        guard let cgImage, let view, let scene = view.snapshot,
          let rowNode = scene.node(rowId), rowNode.generation == nodeGeneration,
          self.activeTiles[rowId]?.nodeGeneration == nodeGeneration
        else { return }
        // The loader may evict the image before the worker paints the row.
        self.warmDecodedImages[rowId, default: [:]][asset.nodeId] =
          RowRasterDecodedAsset(request: asset, image: cgImage)
        self.reportedNaturalSizes[asset.nodeId] = asset
        // Defer repaint if the row is currently more than half a viewport away (avoiding
        // off-screen double-rasterization at 96k pt/s), but record it so scrolling back into
        // view paints the completed image rather than stranding the placeholder.
        let scrollId = scene.parent(rowId)
        if scrollId >= 0, let scroll = view.views[UInt32(scrollId)] as? UIScrollView,
          scroll.bounds.height > 0
        {
          let port = scroll.bounds.height
          let visMin = scroll.contentOffset.y - port * 0.5
          let visMax = scroll.contentOffset.y + port * 1.5
          if rowNode.frame.maxY < visMin || rowNode.frame.minY > visMax {
            self.deferredAssetRepaints[rowId] = (UInt32(scrollId), nodeGeneration)
            return
          }
        }
        let scale = self.currentScale(view)
        if self.repaintTileAfterWarm(
          rowId: rowId, nodeGeneration: nodeGeneration, view: view, scene: scene, scale: scale)
        {
          self.deferredAssetRepaints.removeValue(forKey: rowId)
        } else if scrollId >= 0 {
          self.deferredAssetRepaints[rowId] = (UInt32(scrollId), nodeGeneration)
        }
      }
    }
    if deferredRemote, let scene = view.snapshot {
      let scrollId = scene.parent(rowId)
      if scrollId >= 0 {
        deferredAssetRepaints[rowId] = (UInt32(scrollId), nodeGeneration)
      }
    }
    return !deferredRemote
  }

  func retryDeferredMatchingKey(
    _ key: RowRasterKey, view: SessionView, scene: Snapshot
  ) {
    guard !deferredAssetRepaints.isEmpty else { return }
    let scale = currentScale(view)
    for (rowId, entry) in Array(deferredAssetRepaints) {
      if repaintTileAfterWarm(
        rowId: rowId, nodeGeneration: entry.nodeGeneration, view: view, scene: scene, scale: scale)
      {
        deferredAssetRepaints.removeValue(forKey: rowId)
      }
    }
  }
}

@inline(__always)
private func rowRasterWarmAsset<T: UIView>(
  _: T, _: RowRasterPendingAsset, onScreen _: Bool, _: @escaping (CGImage?) -> Void
) -> (NSString, UUID)? { nil }

@inline(__always)
private func rowRasterUpdateAssetPriority<T: UIView>(
  _: T, _: NSString, _: UUID, onScreen _: Bool
) {}

@inline(__always)
private func rowRasterCancelAsset<T: UIView>(_: T, _: NSString, _: UUID) {}
